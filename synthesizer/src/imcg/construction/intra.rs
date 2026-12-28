use std::collections::HashMap;

use models::{CallStatement, Namespace};

use crate::{
    errors::builder::BuilderError,
    imcg::{
        construction::matching::get_score,
        model::{Call, ServiceCallable},
    },
};

#[derive(Debug)]
pub struct CallGraph {
    pub callables: Vec<ServiceCallable>,
    pub calls: Vec<Call>,
}

impl CallGraph {
    pub fn new(callables: Vec<ServiceCallable>, calls: Vec<Call>) -> Self {
        Self { callables, calls }
    }
}

pub struct CallGraphBuilderImpl {}

impl Default for CallGraphBuilderImpl {
    fn default() -> Self {
        Self::new()
    }
}

impl CallGraphBuilderImpl {
    pub fn new() -> Self {
        Self {}
    }

    pub fn build(
        self,
        callables: &[ServiceCallable],
        callables_map: &HashMap<String, ServiceCallable>,
        call_statements: &[CallStatement],
    ) -> Result<CallGraph, BuilderError> {
        let calls: Vec<Call> = call_statements
            .iter()
            .filter_map(|stmt| {
                let function_hash = stmt.enclosing_function_hash.as_ref()?;
                let source = callables_map.get(function_hash);
                match source {
                    Some(src) => {
                        let target_id = Self::find_target_id(stmt, callables, src)?;
                        Some(Call::new(src.callable.signature.clone(), target_id, None))
                    }
                    None => None,
                }
            })
            .collect();

        Ok(CallGraph::new(callables.to_vec(), calls))
    }

    fn find_target_id(
        call_statement: &CallStatement,
        callables: &[ServiceCallable],
        source: &ServiceCallable,
    ) -> Option<String> {
        // Searching for target that lays in Class, due to invoked_on is not None - Some(class_name)
        if call_statement.invoked_on.is_some() {
            return Self::invoked_on_lookup(call_statement, callables, source);
        }
        // Searching for target using target callable name and callable name matching
        Self::exhaustive_lookup(call_statement, callables, source)
    }

    fn exhaustive_lookup(
        call_statement: &CallStatement,
        callables: &[ServiceCallable],
        source: &ServiceCallable,
    ) -> Option<String> {
        let candidates = callables
            .iter()
            .filter(|callable| callable.service_name == source.service_name);
        best_match(call_statement, source, candidates)
    }

    fn invoked_on_lookup(
        call_statement: &CallStatement,
        callables: &[ServiceCallable],
        source: &ServiceCallable,
    ) -> Option<String> {
        let invoked_on = call_statement.invoked_on.as_deref()?;
        let candidates = callables.iter().filter(|callable| {
            callable.service_name == source.service_name
                && matches!(&callable.callable.namespace, Namespace::Class(c) if c == invoked_on)
        });
        let bare_statement = CallStatement {
            function_name: bare_method_name(&call_statement.function_name).to_string(),
            ..call_statement.clone()
        };
        best_match(&bare_statement, source, candidates)
    }
}

/// Strips the receiver and the argument list from a call expression:
/// `receiver.method(args)` -> `method`.
fn bare_method_name(function_name: &str) -> &str {
    let before_args = function_name.split('(').next().unwrap_or_default();
    before_args.rsplit('.').next().unwrap_or_default().trim()
}

/// Number of leading path components two files share.
fn path_proximity(a: &str, b: &str) -> usize {
    a.split('/')
        .zip(b.split('/'))
        .take_while(|(x, y)| x == y)
        .count()
}

/// Picks the candidate with the highest positive score. Ties go to the
/// candidate whose file is closest to the caller's, then to the smallest
/// signature, so the result never depends on callable order.
fn best_match<'a>(
    call_statement: &CallStatement,
    source: &ServiceCallable,
    candidates: impl Iterator<Item = &'a ServiceCallable>,
) -> Option<String> {
    let source_file = source.callable.file_path.as_str();
    candidates
        .map(|callable| (get_score(callable, call_statement), callable))
        .filter(|(score, _)| *score > 0)
        .map(|(score, callable)| {
            let proximity = path_proximity(source_file, &callable.callable.file_path);
            (score, proximity, callable)
        })
        .min_by(|(score_a, near_a, a), (score_b, near_b, b)| {
            score_b
                .cmp(score_a)
                .then_with(|| near_b.cmp(near_a))
                .then_with(|| a.callable.signature.cmp(&b.callable.signature))
        })
        .map(|(_, _, callable)| callable.callable.signature.clone())
}

#[cfg(test)]
mod tests {
    use models::{Argument, Callable, Parameter};

    use super::*;

    fn callable(class: &str, name: &str, params: &[&str]) -> ServiceCallable {
        callable_in(&format!("src/{class}.java"), class, name, params)
    }

    fn callable_in(file: &str, class: &str, name: &str, params: &[&str]) -> ServiceCallable {
        let method = name.split_whitespace().last().unwrap_or_default();
        let signature = format!("{class}.{method}");
        let parameters = params
            .iter()
            .map(|t| Parameter::without_default_value("p".to_string(), t.to_string()))
            .collect();
        let callable = Callable {
            name: name.to_string(),
            signature: signature.clone(),
            namespace: Namespace::Class(class.to_string()),
            parameters,
            return_type: None,
            is_async: false,
            is_constructor: false,
            hash: signature,
            file_path: file.to_string(),
        };
        ServiceCallable::new(callable, "svc".to_string())
    }

    fn statement(function_name: &str, invoked_on: Option<&str>, args: &[&str]) -> CallStatement {
        CallStatement {
            function_name: function_name.to_string(),
            arguments: args
                .iter()
                .map(|t| Argument {
                    assigned_variable: String::new(),
                    value: "x".to_string(),
                    datatype: Some(t.to_string()),
                })
                .collect(),
            enclosing_function_name: None,
            enclosing_class_name: None,
            enclosing_function_hash: None,
            is_self_invoke: false,
            is_super_invoke: false,
            invoked_on: invoked_on.map(str::to_string),
            is_decorator: false,
            source_span: Default::default(),
        }
    }

    fn target(stmt: &CallStatement, callables: &[ServiceCallable]) -> Option<String> {
        let source = callable_in("src/Caller.java", "Caller", "void caller()", &[]);
        CallGraphBuilderImpl::find_target_id(stmt, callables, &source)
    }

    #[test]
    fn invoked_on_call_picks_called_method_whatever_the_order() {
        let mut callables = vec![
            callable("State", "State fromValue(String)", &["String"]),
            callable("State", "String getValue()", &[]),
        ];
        let stmt = statement("state.getValue()", Some("State"), &[]);
        assert_eq!(
            target(&stmt, &callables).as_deref(),
            Some("State.getValue()")
        );
        callables.reverse();
        assert_eq!(
            target(&stmt, &callables).as_deref(),
            Some("State.getValue()")
        );
    }

    #[test]
    fn receiver_class_without_the_method_gives_no_edge() {
        let callables = vec![
            callable("State", "State fromValue(String)", &["String"]),
            callable("Other", "void setState(State)", &["State"]),
        ];
        let stmt = statement("other.setState(s)", Some("State"), &["State"]);
        assert_eq!(target(&stmt, &callables), None);
    }

    #[test]
    fn score_ties_do_not_depend_on_order() {
        let mut callables = vec![
            callable("B", "void run(int)", &["int"]),
            callable("A", "void run(int)", &["int"]),
        ];
        let stmt = statement("run", None, &["int"]);
        let first = target(&stmt, &callables);
        callables.reverse();
        assert_eq!(first, target(&stmt, &callables));
        assert_eq!(first.as_deref(), Some("A.run(int)"));
    }

    #[test]
    fn score_ties_prefer_the_callers_neighbourhood() {
        let mut callables = vec![
            callable_in("v1/api/helpers.py", "Helpers", "run(x)", &["int"]),
            callable_in("v3/api/helpers.py", "Helpers3", "run(x)", &["int"]),
        ];
        let source = callable_in("v3/api/routes.py", "Routes", "route()", &[]);
        let stmt = statement("run", None, &["int"]);
        for _ in 0..2 {
            let found = CallGraphBuilderImpl::find_target_id(&stmt, &callables, &source);
            assert_eq!(found.as_deref(), Some("Helpers3.run(x)"));
            callables.reverse();
        }
    }
}
