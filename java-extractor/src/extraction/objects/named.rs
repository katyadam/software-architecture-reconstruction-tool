//! The objects that a method calls by a name or where it makes them, for calls that also pass a
//! value: `new Client("http://beta").load("/items")`.

use models::{
    AssignmentKey, ParsedCallStatement, ParsedCallable, Scope, ir::project::TypedFileRecord,
};
use statix::call_site::count_bindings;

use super::{
    Class, Finder, Names,
    constructors::Made,
    index::{class_around, method_in},
};
use crate::{
    extraction::{
        calls::targets::{Method, last_part},
        initializers::is_in_initializer,
    },
    parsing::calls::split_receiver_and_name,
};

impl<'a> Finder<'a, '_> {
    /// `client.base` for each object `client` that `method` calls and whose only value is known.
    /// `method` runs on `made`, an object of `class`, and starts with `names`.
    pub fn named(&self, method: Method<'a>, class: Class<'a>, made: &Made, names: &Names) -> Names {
        let (file, callable) = method;
        let mut found = Names::new();
        for call in calls_in(file, Some(&callable.metadata.hash)) {
            let receiver = split_receiver_and_name(&call.metadata.function_name);
            let Some((receiver, _)) = receiver.filter(|(object, _)| !object.is_empty()) else {
                continue;
            };
            let Some(maker) = maker_of(receiver, call, method, class) else {
                continue;
            };
            let hash = maker.metadata.enclosing_function_hash.as_deref();
            let around = hash.and_then(|hash| method_in(file, hash));
            let of_constructor = hash.and_then(|hash| made.parameters.get(hash));
            let known = match hash == Some(callable.metadata.hash.as_str()) {
                true => names.clone(),
                false => of_constructor.cloned().unwrap_or_default(),
            };
            let Some(class) = self.objects.class_made((file, maker)) else {
                continue;
            };
            let arguments = self.texts((file, maker), around, &known);
            let object = self.construct(class, Some(&arguments));
            let fields = self.fields_seen(class, &object, true).into_iter();
            found.extend(fields.map(|(field, text)| (format!("{receiver}.{field}"), text)));
        }
        found
    }
}

/// The `new` expression that gives `receiver` its only value, where `call` in `method` uses it.
fn maker_of<'a>(
    receiver: &str,
    call: &ParsedCallStatement,
    (file, method): Method<'a>,
    (_, path): Class<'a>,
) -> Option<&'a ParsedCallStatement> {
    let hash = &method.metadata.hash;
    if receiver.starts_with("new ") {
        return creation(receiver, file, Some(hash));
    }
    let types = &file.declared_types;
    let name = receiver.strip_prefix("this.").unwrap_or(receiver);
    if types
        .bound
        .get(hash)
        .is_some_and(|names| names.contains(receiver))
    {
        let scope = Scope::Function(call.metadata.enclosing_function_name.clone()?);
        let is_only = count_bindings(&method.ast.statements, name) == 1;
        return creation(
            value(file, scope, name).filter(|_| is_only)?,
            file,
            Some(hash),
        );
    }
    maker_of_field(name, (file, path))
}

/// The `new` expression that the declaration of a field or the only constructor gives it.
fn maker_of_field<'a>(name: &str, (file, path): Class<'a>) -> Option<&'a ParsedCallStatement> {
    let types = &file.declared_types;
    let field = format!("{path}.{name}");
    if !types.assigned.contains(&field) {
        let scope = Scope::Class(last_part(path).to_string());
        return creation(value(file, scope, name)?, file, None);
    }
    if types.reset.contains(&field) || types.assigned.contains(name) {
        return None;
    }
    // Set by the only constructor.
    let is_own = |scope: &Scope| match scope {
        Scope::Function(header) => header.split('(').next() == Some(last_part(path)),
        _ => false,
    };
    let is_set = |key: &AssignmentKey| {
        is_own(&key.scope)
            && key
                .variable_name
                .strip_prefix("this.")
                .unwrap_or(&key.variable_name)
                == name
    };
    let mut set = file
        .assignments
        .iter()
        .filter(|(key, a)| is_set(key) && !a.value.is_empty());
    let (_, only) = set.next().filter(|_| set.next().is_none())?;
    let is_own = |c: &&ParsedCallable| {
        c.metadata.is_constructor && class_around((file, c)).is_some_and(|(_, own)| own == path)
    };
    let makers = file.callables.iter().filter(is_own);
    let mut makers = makers.filter_map(|c| creation(&only.value, file, Some(&c.metadata.hash)));
    makers.next()
}

fn value<'a>(file: &'a TypedFileRecord, scope: Scope, name: &str) -> Option<&'a str> {
    let variable_name = name.to_string();
    let assignment = file.assignments.get(&AssignmentKey {
        scope,
        variable_name,
    })?;
    Some(&assignment.value)
}

/// The call that `source`, `new Client(..)`, is in the method `hash` or in a field.
fn creation<'a>(
    source: &str,
    file: &'a TypedFileRecord,
    hash: Option<&str>,
) -> Option<&'a ParsedCallStatement> {
    let squeezed = |text: &str| text.split_whitespace().collect::<String>();
    let made = squeezed(source.strip_prefix("new ")?);
    calls_in(file, hash).find(|call| squeezed(&call.metadata.function_name) == made)
}

fn calls_in<'a, 'h>(
    file: &'a TypedFileRecord,
    hash: Option<&'h str>,
) -> impl Iterator<Item = &'a ParsedCallStatement> + use<'a, 'h> {
    let calls = file.call_statements.iter();
    let has_locals = |c: &ParsedCallStatement| {
        let scope = c.metadata.enclosing_function_name.clone();
        let scope = scope.map(Scope::Function);
        let mut variables = file.assignments.keys();
        variables.any(|key| Some(&key.scope) == scope.as_ref())
    };
    calls.filter(move |c| match hash {
        Some(_) => c.metadata.enclosing_function_hash.as_deref() == hash,
        None => is_in_initializer(c) && !has_locals(c),
    })
}
