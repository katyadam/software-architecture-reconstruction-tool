//! What a function gives for the values that its callers pass, for results that can also use a
//! partly known one, like a URL.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use models::{
    Argument, ParsedCallStatement, ParsedCallable, RestCall,
    ir::{
        language_rules::CallIn,
        origins::{Files, add},
        project::TypedFileRecord,
    },
};
use statix::{
    expr::text_default,
    objects::{MadeObject, Object},
    symbolic::is_own_field,
};

use super::{
    argument_texts::{ArgumentTexts, is_known, is_unknown},
    call_sites::Callers,
    wrappers::{FunctionId, inside, with_argument, without_value},
};
use crate::language_rules::rules;
use crate::pipeline::pass3::{
    environment::pass_module::MODULE_CALLABLE_NAME, values::evaluations::Evaluations,
};

/// A path that no source has, to see whether a parameter matters.
const PROBE: &str = "/$probe";
const OTHER_PROBE: &str = "/$other";

/// Results, each with the ways to them.
type Passed<T> = Vec<(T, Vec<Route>)>;

/// How a value gets to a function.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Route {
    pub files: Files,
    /// The calls that pass on a known value.
    calls: BTreeSet<CallId>,
}

/// The results of a function that runs on this object, with these defaults of its parameters.
type Evaluate<'e, T> = &'e dyn Fn(&Object, Option<&ParsedCallable>) -> Vec<T>;

pub(crate) struct PassedValues<'e, 'a> {
    pub evaluations: &'e Evaluations<'a>,
    callers: Callers<'a>,
    pub enums: &'a HashMap<String, Vec<String>>,
    /// What each function sees of the objects that it can run on.
    objects: RefCell<HashMap<FunctionId, Rc<Vec<MadeObject>>>>,
    /// The calls that pass a known value to a request: see [`Site::done_in`].
    ///
    /// [`Site::done_in`]: models::ir::origins::Site::done_in
    followed: RefCell<HashMap<CallId, Vec<(String, Files)>>>,
}

/// The function that a call is in, its offset there and its arguments: `a(x).b(y)` is two calls at
/// one offset.
type CallId = (FunctionId, u32, Vec<String>);

fn call_id(file: &str, hash: &str, offset: u32, arguments: &[Argument]) -> CallId {
    let arguments = arguments.iter().map(|a| a.value.clone()).collect();
    ((file.to_string(), hash.to_string()), offset, arguments)
}

/// A call as its function sees it.
struct Given {
    /// The function with the values as defaults; `None` if none is known.
    function: Option<ParsedCallable>,
    routes: Vec<Route>,
    /// The attributes of the object that the call runs it on, if they are known.
    object: Object,
}

impl<'e, 'a> PassedValues<'e, 'a> {
    pub fn new(
        evaluations: &'e Evaluations<'a>,
        callers: Callers<'a>,
        enums: &'a HashMap<String, Vec<String>>,
    ) -> Self {
        Self {
            evaluations,
            callers,
            enums,
            objects: RefCell::default(),
            followed: RefCell::default(),
        }
    }

    /// Where the requests are that `call` in `file` leads to.
    pub fn done_in(
        &self,
        file: &str,
        call: &RestCall,
        offset: Option<u32>,
    ) -> Vec<(String, Files)> {
        let (hash, arguments) = (&call.function_hash, &call.call_arguments);
        let id = offset.map(|offset| call_id(file, hash, offset, arguments));
        let followed = self.followed.borrow();
        id.and_then(|id| followed.get(&id).cloned())
            .unwrap_or_default()
    }

    /// A request in `file` has a URL with the values that come these ways.
    pub fn remember(&self, file: &str, routes: &[Route]) {
        let mut followed = self.followed.borrow_mut();
        for Route { files, calls } in routes {
            for call in calls {
                let known = followed.entry(call.clone()).or_default();
                let done = (file.to_string(), files.clone());
                if !known.contains(&done) {
                    known.push(done);
                }
            }
        }
    }

    /// What `evaluate` gives for each call of the function `hash` of `file`, which can run on
    /// `objects`. Nothing if no caller passes a known value that matters. A caller without one
    /// gives what the function gives alone. `around`: the functions whose calls are followed.
    pub fn follow<T: PartialEq>(
        &self,
        (file, hash): (&'a TypedFileRecord, &str),
        objects: &[MadeObject],
        around: &[FunctionId],
        evaluate: Evaluate<T>,
    ) -> Passed<T> {
        let function = self.evaluations.open(file).and_then(|e| e.function(hash));
        let around = inside(around, file, hash);
        let (Some(function), Some(around)) = (function, around) else {
            return vec![];
        };
        if function.metadata.parameters.is_empty() {
            return vec![];
        }
        let calls = self.callers.calls_of(&function.metadata, file.language);
        if calls.is_empty() {
            return vec![];
        }
        let matters = parameters_that_matter(&function, objects, evaluate);
        if matters.is_empty() {
            return vec![];
        }
        let calls = calls.into_iter();
        let given = calls.flat_map(|(file, call)| {
            let mut given = self.given(&function, &matters, (file, call), &around);
            if is_inside(&around, (file, call)) {
                // It passes on what it gets itself.
                given.retain(|given| given.function.is_some());
            }
            given
        });
        let given: Vec<Given> = given.collect();
        if given.iter().all(|given| given.function.is_none()) {
            return vec![];
        }
        let mut found = results_for(given, objects, evaluate);
        // A default is a possible value, also if every known caller passes another one.
        let mut parameters = function.metadata.parameters.iter();
        if parameters.all(|p| !matters.contains(&p.name) || text_default(p).is_some()) {
            for (on, made_by) in objects {
                for item in evaluate(on, None) {
                    add(&mut found, item, made_in(made_by));
                }
            }
        }
        found
    }

    /// What `call` passes to `function` for the parameters that matter: once for each
    /// combination of values that belong together.
    fn given(
        &self,
        function: &ParsedCallable,
        matters: &[String],
        (file, call): CallIn<'a>,
        around: &[FunctionId],
    ) -> Vec<Given> {
        let passed = rules(file.language).passed_arguments(&function.metadata, &call.metadata);
        let mut passed = passed.unwrap_or_default();
        passed.retain(|(parameter, _)| matters.contains(parameter));
        let (names, sources): (Vec<_>, Vec<_>) = passed.into_iter().unzip();
        let arguments = self.arguments((file, call), &sources, around).into_iter();
        let own = call.metadata.enclosing_function_hash.as_deref();
        let id = call_id(
            &file.file_path,
            own.unwrap_or_default(),
            call.offset(),
            &call.metadata.arguments,
        );
        let given = arguments.map(|((values, object), mut routes)| {
            let is_any_known = values.iter().any(|text| is_known(text));
            if is_any_known {
                for route in &mut routes {
                    route.calls.insert(id.clone());
                }
            }
            let with_values = || {
                let arguments = names.iter().zip(&values).zip(&sources);
                arguments.fold(
                    function.clone(),
                    |function, ((name, value), source)| match source.trim() {
                        "None" => without_value(function, name),
                        _ => {
                            let value = Some(value).filter(|value| !is_unknown(value));
                            with_argument(function, name, value.map(String::as_str))
                        }
                    },
                )
            };
            Given {
                function: is_any_known.then(with_values),
                routes,
                object,
            }
        });
        given.collect()
    }

    /// The values that `sources`, arguments of `call`, have together, and the object that it runs
    /// its function on.
    fn arguments(
        &self,
        (file, call): CallIn<'a>,
        sources: &[String],
        around: &[FunctionId],
    ) -> Passed<(Vec<String>, Object)> {
        let mut callables = file.callables.iter();
        let mut module = || callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME);
        let own = call.metadata.enclosing_function_hash.clone();
        let hash = own.or_else(|| Some(module()?.metadata.hash.clone()));
        let hash = hash.unwrap_or_default();
        let objects = self.objects_of(file, &hash);
        let Some(texts) = ArgumentTexts::new(self, (file, call), &hash, sources) else {
            return vec![];
        };
        let evaluate = |object: &Object, variant: Option<&ParsedCallable>| {
            let values = texts.values(object, variant).into_iter();
            let on = object_of(call, object);
            values.map(|values| (values, on.clone())).collect()
        };
        let mut found = self.follow((file, &hash), &objects, around, &evaluate);
        if found.is_empty() {
            for (object, made_by) in objects.iter() {
                for item in evaluate(object, None) {
                    add(&mut found, item, made_in(made_by));
                }
            }
        }
        for route in found.iter_mut().flat_map(|(_, routes)| routes) {
            route.files.insert(file.file_path.clone());
        }
        found
    }

    fn objects_of(&self, file: &'a TypedFileRecord, hash: &str) -> Rc<Vec<MadeObject>> {
        let id = (file.file_path.clone(), hash.to_string());
        if let Some(objects) = self.objects.borrow().get(&id) {
            return objects.clone();
        }
        let objects = self.evaluations.objects_of(file, &[hash]).remove(hash);
        let objects = objects.filter(|objects| !objects.is_empty());
        let objects = objects.unwrap_or_else(|| vec![(Object::new(), vec![Files::new()])]);
        let objects = Rc::new(objects);
        self.objects.borrow_mut().insert(id, objects.clone());
        objects
    }
}

/// Is `call` in one of the functions `around`?
fn is_inside(around: &[FunctionId], (file, call): CallIn<'_>) -> bool {
    let hash = call.metadata.enclosing_function_hash.as_ref();
    let mut around = around.iter();
    around.any(|(path, function)| *path == file.file_path && Some(function) == hash)
}

/// What `evaluate` gives for each of `given` on the objects of `objects` that it can run on, and
/// alone for the others: their calls are not known.
fn results_for<T: PartialEq>(
    given: Vec<Given>,
    objects: &[MadeObject],
    evaluate: Evaluate<T>,
) -> Passed<T> {
    let mut found = Vec::new();
    let mut left: Vec<_> = objects.iter().filter(|(on, _)| !on.is_empty()).collect();
    for call in given {
        let own = [(call.object.clone(), vec![Files::new()])];
        let fitting = match &fitting(objects, &call.object)[..] {
            [] if call.object.is_empty() => objects.iter().collect(),
            [] => own.iter().collect(),
            fitting => fitting.to_vec(),
        };
        left.retain(|made| !fitting.iter().any(|other| std::ptr::eq(*made, *other)));
        for (on, made_by) in fitting {
            let routes = match call.object.is_empty() {
                true => pairs(&call.routes, made_by),
                false => call.routes.clone(),
            };
            for item in evaluate(on, call.function.as_ref()) {
                add(&mut found, item, routes.clone());
            }
        }
    }
    for (on, made_by) in left {
        for item in evaluate(on, None) {
            add(&mut found, item, made_in(made_by));
        }
    }
    found
}

fn made_in(files: &[Files]) -> Vec<Route> {
    pairs(&[Route::default()], files)
}

/// The parameters of `function` whose value changes a result, alone or beside values of the others:
/// `base + path` has a text only with both.
fn parameters_that_matter<T: PartialEq>(
    function: &ParsedCallable,
    objects: &[MadeObject],
    evaluate: Evaluate<T>,
) -> Vec<String> {
    let names: Vec<_> = (function.metadata.parameters.iter().map(|p| &p.name)).collect();
    let with = |function: &ParsedCallable, name: &str, value| {
        with_argument(function.clone(), name, Some(value))
    };
    let given = names
        .iter()
        .fold(function.clone(), |f, n| with(&f, n, PROBE));
    let results = |function: &ParsedCallable| {
        let results = objects.iter().map(|(on, _)| evaluate(on, Some(function)));
        results.collect::<Vec<_>>()
    };
    let (alone, together) = (results(function), results(&given));
    let matters = names.iter().filter(|name| {
        alone != together
            && (results(&with(function, name, PROBE)) != alone
                || results(&with(&given, name, OTHER_PROBE)) != together)
    });
    matters.map(|name| name.to_string()).collect()
}

/// What `call` tells of the object that it runs a method on: `client.base` is `self.base` there.
/// `seen`: the names where the call is.
fn object_of(call: &ParsedCallStatement, seen: &Object) -> Object {
    let Some((receiver, _)) = call.metadata.function_name.rsplit_once('.') else {
        return Object::new();
    };
    let receiver = match receiver == "super" || receiver.starts_with("super(") {
        true => "self",
        false => receiver,
    };
    let own = seen.iter().filter_map(|(name, values)| {
        let attribute = name.strip_prefix(receiver)?.strip_prefix('.')?;
        Some((format!("self.{attribute}"), values.clone()))
    });
    own.collect()
}

/// Those of `objects` that can be `object`: with the same attributes, else with no other value of
/// one.
fn fitting<'o>(objects: &'o [MadeObject], object: &Object) -> Vec<&'o MadeObject> {
    let is_same = |made: &MadeObject| fields(made).eq(object);
    let can_be = |made: &MadeObject| {
        let mut fields = fields(made);
        fields.all(|(name, values)| object.get(name).is_none_or(|known| known == values))
    };
    let those = |fits: &dyn Fn(&MadeObject) -> bool| {
        let fitting = objects.iter().filter(|made| fits(made));
        Some(fitting.collect::<Vec<_>>()).filter(|fitting| !fitting.is_empty())
    };
    those(&is_same)
        .or_else(|| those(&can_be))
        .unwrap_or_default()
}

/// The attributes of an object, without other names that its function sees.
fn fields((object, _): &MadeObject) -> impl Iterator<Item = (&String, &Vec<String>)> {
    object.iter().filter(|(name, _)| is_own_field(name))
}

/// Each of `routes` with each of `objects`, the files that make an object.
fn pairs(routes: &[Route], objects: &[Files]) -> Vec<Route> {
    let pair = |route: &Route, files: &Files| Route {
        files: &route.files | files,
        calls: route.calls.clone(),
    };
    let pairs = routes
        .iter()
        .flat_map(|r| objects.iter().map(move |o| pair(r, o)));
    pairs.collect()
}
