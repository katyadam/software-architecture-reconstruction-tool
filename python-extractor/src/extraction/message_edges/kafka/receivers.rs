//! What the methods with the names of Kafka clients are called on: `send` of a socket, or
//! `subscribe` of an MQTT client, does not reach a topic.

use models::{
    CommunicationProtocol, MessageEdge, Namespace, ParsedCallStatement,
    ir::{
        ast::{Expr, Stmt},
        language::Language,
        project::{Sited, TypedFileRecord},
    },
};
use statix::{python::parser::parse_expression, symbolic::is_none};

use super::{
    library_objects::{LibraryObjects, MAX_STEPS, imports_of, is_kafka, is_rebound},
    place::{Place, is_bound, module_of, place_of},
};
use crate::extraction::module_imports::Modules;

/// Drops the Kafka edges of calls on an object that is surely from another library.
pub fn drop_foreign(files: &mut [TypedFileRecord]) {
    let kept: Vec<Vec<bool>> = {
        let python = files.iter().filter(|f| f.language == Language::Python);
        let objects = LibraryObjects {
            files,
            modules: Modules::new(python, vec![]),
        };
        let kept = files.iter().map(|file| {
            let edges = file.raw_message_edges.iter();
            let is_kept = |edge: &Sited<MessageEdge>| {
                !is_python_kafka(file, edge) || !objects.is_foreign(file, edge)
            };
            edges.map(is_kept).collect()
        });
        kept.collect()
    };
    for (file, kept) in files.iter_mut().zip(kept) {
        let mut kept = kept.into_iter();
        file.raw_message_edges
            .retain(|_| kept.next().unwrap_or(true));
    }
}

fn is_python_kafka(file: &TypedFileRecord, edge: &MessageEdge) -> bool {
    file.language == Language::Python && edge.protocol == CommunicationProtocol::Kafka
}

impl<'a> LibraryObjects<'a> {
    /// Is the call of `edge` made on an object from another library?
    fn is_foreign(&self, file: &'a TypedFileRecord, edge: &Sited<MessageEdge>) -> bool {
        let is_its = |call: &&ParsedCallStatement| {
            let hash = call.metadata.enclosing_function_hash.as_deref();
            edge.offset == Some(call.offset())
                && edge.function_hash == hash.unwrap_or_default()
                && edge.call_arguments == call.metadata.arguments
        };
        // Methods of two classes can have the same text.
        let mut calls = file.call_statements.iter().filter(is_its).peekable();
        calls.peek().is_some() && calls.all(|call| self.is_foreign_call(file, call))
    }

    fn is_foreign_call(&self, file: &'a TypedFileRecord, call: &'a ParsedCallStatement) -> bool {
        let (Some(callee), Some(place)) = (
            parse_expression(&call.metadata.function_name),
            place_of(file, call),
        ) else {
            return false;
        };
        let Expr::Attr { object, field } = callee else {
            return self.value(&callee, place, MAX_STEPS);
        };
        if is_kafka(&field) {
            return false;
        }
        let is_own = match &*object {
            Expr::Var(name) => name == "self",
            Expr::Call { name, receiver, .. } => name == "super" && receiver.is_none(),
            _ => false,
        };
        match (is_own, place.class) {
            (true, Some(class)) => self.inherits(file, class, &field, MAX_STEPS),
            _ => self.value(&object, place, MAX_STEPS) || self.is_function(&object, place),
        }
    }

    /// Is `object` a function? A task that a decorator makes of one has `send`, a client is none.
    fn is_function(&self, object: &Expr, place: Place<'a>) -> bool {
        let Expr::Var(name) = object else {
            return false;
        };
        let mut imports = imports_of(place.file, name);
        let (module, own_name) = match imports.next() {
            None => (module_of(place.file), name),
            Some(import) => match self.modules.target_of(import, place.file) {
                Some(module) if imports.next().is_none() => (module_of(module), &import.orig_name),
                _ => return false,
            },
        };
        let is_sure = |module: &Place| {
            !is_bound(name, place)
                && !is_bound(own_name, *module)
                && !is_rebound(module.file, own_name)
        };
        let Some(Place { file, .. }) = module.filter(is_sure) else {
            return false;
        };
        let named = file.callables.iter().filter(|c| {
            matches!(c.metadata.namespace, Namespace::Module(_))
                && c.metadata.name.split('(').next() == Some(own_name)
        });
        // `@LocalProxy` gives what the function returns.
        let mut named = named.peekable();
        named.peek().is_some() && !named.any(|c| returns_value(&c.ast.statements))
    }

    /// Does `class` have `method` from a class of another library?
    fn inherits(&self, file: &'a TypedFileRecord, class: &str, method: &str, steps: usize) -> bool {
        let (Some(declared), Some(steps)) =
            (file.declared_types.classes.get(class), steps.checked_sub(1))
        else {
            return false;
        };
        let mut bases = declared.bases.iter().filter(|base| *base != "object");
        let is_foreign = |base: &String| match file.declared_types.classes.contains_key(base) {
            true => self.inherits(file, base, method, steps),
            false => self.annotation(base, file, steps),
        };
        let set = self.set_by_methods(file, class, method, steps);
        !declared.methods.contains_key(method)
            && set.is_some_and(|set| set.is_empty())
            && bases.clone().next().is_some()
            && bases.all(is_foreign)
    }
}

/// Does a statement return something else than `None`?
fn returns_value(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Return(value) => !is_none(value),
        Stmt::If {
            then_branch: first,
            else_branch: second,
            ..
        } => returns_value(first) || returns_value(second.as_deref().unwrap_or_default()),
        Stmt::TryCatch {
            try_branch: first,
            catch_branch: second,
        } => returns_value(first) || returns_value(second),
        _ => false,
    })
}
