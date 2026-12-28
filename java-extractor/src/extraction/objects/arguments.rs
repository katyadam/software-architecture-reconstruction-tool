//! The values of the arguments of a call, for each way to it.

use std::rc::Rc;

use models::{
    CallStatement, Callable, Namespace, ParsedCallable,
    ir::{
        ast::Expr,
        language_rules::CallIn,
        origins::{Files, add},
        project::TypedFileRecord,
    },
    placeholders::names_secret,
};
use statix::{
    java::parser::parse_expression,
    objects::Env,
    strings::{is_number, split_concat, unquote},
};

use super::{
    Class, Finder, Names,
    constructors::Made,
    index::{MadeBy, class_around, method_in},
};
use crate::extraction::{
    calls::{http_methods::method_text, targets::Method},
    constants::inherits,
    initializers::INITIALIZER,
    restcalls::evaluation::service_lookup::ServiceLookups,
};

/// The arguments of one call, with the text of each that is known and its type.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Arguments {
    pub texts: Vec<Option<String>>,
    pub types: Vec<Option<String>>,
}

/// Something with each set of files that gives it.
type Found<T> = Vec<(T, Vec<Files>)>;

impl<'a> Finder<'a, '_> {
    /// The objects that the methods of `class` run on. `depth`: how many makers are followed.
    pub fn made(&self, class: Class<'a>, depth: usize) -> Rc<Vec<MadeBy<'a>>> {
        let key = (class.0.file_path.as_str(), class.1, depth, self.is_blank);
        if let Some(made) = self.objects.made.borrow().get(&key) {
            return made.clone();
        }
        let mut classes = self.objects.subclasses(class);
        // Else nobody makes it, but its subclasses.
        let is_managed = class.0.declared_types.managed.contains(class.1);
        if classes.is_empty() || is_managed || !self.objects.makers(class).is_empty() {
            classes.push(class);
        }
        let mut found = Vec::new();
        for class in classes {
            let makers = self.objects.makers(class);
            let mut made = Vec::new();
            if makers.is_empty() || class.0.declared_types.managed.contains(class.1) {
                let own = Files::from([class.0.file_path.clone()]);
                made.push((self.construct(class, None), vec![own]));
            }
            for maker in makers {
                for (mut arguments, files) in self.arguments(maker, depth) {
                    if self.is_blank {
                        arguments.texts.fill(None);
                    }
                    add(&mut made, self.construct(class, Some(&arguments)), files);
                }
            }
            found.extend(made.into_iter().map(|(made, files)| (class, made, files)));
        }
        let found = Rc::new(found);
        self.objects.made.borrow_mut().insert(key, found.clone());
        found
    }

    /// The objects of `class` that `method` can run on. An initialiser runs before the constructor
    /// gives the fields their values, so nothing is known of its object.
    pub fn objects_for(
        &self,
        method: Method<'a>,
        class: Class<'a>,
        depth: usize,
    ) -> Rc<Vec<MadeBy<'a>>> {
        if method.1.metadata.name != INITIALIZER {
            return self.made(class, depth);
        }
        let own = Files::from([class.0.file_path.clone()]);
        Rc::new(vec![(class, Made::default(), vec![own])])
    }

    /// The arguments of `call`, with the files that give them. Where they need more than the code
    /// around it, once for each object and each call that this runs for.
    fn arguments(&self, (file, call): CallIn<'a>, depth: usize) -> Found<Arguments> {
        let own = Files::from([file.file_path.clone()]);
        let hash = call.metadata.enclosing_function_hash.as_deref();
        let method = hash.and_then(|hash| method_in(file, hash));
        let alone = self.texts((file, call), method, &Names::new());
        let is_known = alone.texts.iter().all(Option::is_some);
        let (Some(method), false) = (method, is_known || depth == 0) else {
            return vec![(alone, vec![own])];
        };
        let mut found = Vec::new();
        for (names, files) in self.ways_to((file, method), depth - 1) {
            let files = files.iter().map(|files| files | &own).collect();
            add(
                &mut found,
                self.texts((file, call), Some(method), &names),
                files,
            );
        }
        found
    }

    /// What `method` sees at its start: the fields of its object and the values of its parameters.
    fn ways_to(&self, method: Method<'a>, depth: usize) -> Found<Names> {
        let nothing = || vec![(Names::new(), vec![Files::new()])];
        let mut objects = Vec::new();
        if let Some(class) = class_around(method) {
            for (of, made, files) in self.objects_for(method, class, depth).iter() {
                if self.objects.runs(*of, class, method.1) {
                    let names = self.names_in(method, class, made);
                    add(&mut objects, names, files.clone());
                }
            }
        }
        let parameters = &method.1.metadata.parameters;
        let is_called = !method.1.metadata.is_constructor && !parameters.is_empty();
        let calls = is_called.then(|| self.objects.calls_of(method));
        let mut passed = Vec::new();
        for call in calls.into_iter().flatten() {
            for (arguments, files) in self.arguments(call, depth) {
                add(&mut passed, by_name(&method.1.metadata, &arguments), files);
            }
        }
        if passed.is_empty() {
            return if objects.is_empty() {
                nothing()
            } else {
                objects
            };
        }
        if objects.iter().all(|(names, _)| names.is_empty()) {
            return passed;
        }
        // Which call runs on which object is not known: each alone.
        if objects.len() > 1 && passed.len() > 1 {
            objects.extend(passed);
            return objects;
        }
        let mut both = Vec::new();
        for (names, files) in &objects {
            for (arguments, others) in &passed {
                let mut names = names.clone();
                names.extend(arguments.clone());
                let files = files.iter().flat_map(|a| others.iter().map(move |b| a | b));
                add(&mut both, names, files.collect());
            }
        }
        both
    }

    /// The names in `method` of `class` that the object `made` gives a value.
    pub fn names_in(&self, method: Method<'a>, class: Class<'a>, made: &Made) -> Names {
        let hash = &method.1.metadata.hash;
        let types = &method.0.declared_types;
        let is_bound = |name: &str| types.bound.get(hash).is_some_and(|b| b.contains(name));
        let mut names = Names::new();
        for (field, text) in self.fields_seen(class, made, false) {
            // `this` in an anonymous class is another object.
            if !types.anonymous.contains_key(hash) {
                names.insert(format!("this.{field}"), text.clone());
            }
            let (file, index) = (method.0, &self.objects.index);
            let is_hidden =
                types.anonymous.contains_key(hash) && inherits(hash, &field, ("", ""), file, index);
            if !is_bound(&field) && !is_hidden {
                names.insert(field, text);
            }
        }
        names.extend(made.parameters.get(hash).cloned().unwrap_or_default());
        names
    }

    /// The arguments of `call` in `method`, where the names have the values `known` at its start.
    pub fn texts(
        &self,
        (file, call): CallIn<'a>,
        method: Option<&ParsedCallable>,
        known: &Names,
    ) -> Arguments {
        let evaluate = self.evaluate;
        let CallStatement { arguments, .. } = &call.metadata;
        let function = method.and_then(|m| evaluate.function(file, &m.metadata.hash));
        let bound = method.and_then(|m| file.declared_types.bound.get(&m.metadata.hash));
        let mut names = function.map_or_else(Env::new, |function| {
            let names = evaluate.names_at(file, &function, Some(call.offset()), &env_of(known));
            Env::clone(&names)
        });
        // Any other name can be one of another class.
        names.retain(|name, _| known.contains_key(name) || bound.is_some_and(|b| b.contains(name)));
        let class = call.metadata.enclosing_class_name.as_deref();
        let around = method.map_or_else(
            || initializer(class.unwrap_or_default()),
            |m| m.metadata.clone(),
        );
        let text = |source: &str| self.text(source, file, &around, &names);
        Arguments {
            texts: arguments.iter().map(|a| text(&a.value)).collect(),
            types: arguments.iter().map(|a| a.datatype.clone()).collect(),
        }
    }

    /// The text of the expression `source` in the method `around`, where the names have the values
    /// `names`.
    pub fn text(
        &self,
        source: &str,
        file: &'a TypedFileRecord,
        around: &Callable,
        names: &Env,
    ) -> Option<String> {
        let is_secret = |operand: &&str| {
            let name = operand.trim().rsplit('.').next().unwrap_or(operand);
            unquote(operand).is_none() && names_secret(name)
        };
        if split_concat(source).iter().any(is_secret) {
            return None;
        }
        let lookups = ServiceLookups::new(file, self.objects.files, &self.objects.index, around);
        let written = self.objects.with_methods.then(|| parse_expression(source));
        if let Some(Expr::Literal(method)) =
            written.flatten().and_then(|e| method_text(&e, &lookups))
        {
            return Some(method);
        }
        let source = lookups.rewrite_template(source);
        let value = self
            .evaluate
            .value(file, &parse_expression(&source)?, names);
        // Numbers are added.
        let is_sum = |text: &str| split_concat(&source).len() > 1 && is_number(text);
        text_of(&value).filter(|text| !is_sum(text))
    }
}

/// The known ones of `arguments` by the parameters of `method`.
pub(super) fn by_name(method: &Callable, arguments: &Arguments) -> Names {
    let named = method.parameters.iter().zip(&arguments.texts);
    let named = named.filter(|(p, _)| !names_secret(&p.name));
    let known = named.filter_map(|(p, text)| Some((p.name.clone(), text.clone()?)));
    known.collect()
}

pub(super) fn env_of(names: &Names) -> Env {
    let texts = names.iter().map(|(name, text)| {
        let value = Expr::Literal(text.clone());
        (name.clone(), (Some("String".to_string()), value))
    });
    texts.collect()
}

/// The text that `value` is, with a hole for what is not known behind the host of a URL.
pub(super) fn text_of(value: &Expr) -> Option<String> {
    let has_host = |text: &str| {
        let host = text.split_once("://").map(|(_, rest)| rest);
        host.is_some_and(|rest| rest.find([':', '/']).is_some_and(|end| end > 0))
    };
    match value {
        Expr::Literal(text) => Some(text.clone()),
        Expr::Concat(left, right) => {
            let left = text_of(left)?;
            let right = text_of(right).or_else(|| has_host(&left).then(|| "{value}".to_string()));
            Some(left + &right?)
        }
        _ => None,
    }
}

/// Stands for the code of `class` outside of methods.
pub(in crate::extraction) fn initializer(class: &str) -> Callable {
    Callable {
        name: String::new(),
        signature: String::new(),
        namespace: Namespace::Class(class.to_string()),
        parameters: vec![],
        return_type: None,
        is_async: false,
        is_constructor: false,
        hash: String::new(),
        file_path: String::new(),
    }
}
