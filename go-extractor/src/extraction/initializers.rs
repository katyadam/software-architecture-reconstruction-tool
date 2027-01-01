//! Package variables: the calls in their values run before `main`, those in function literals
//! later. Each variable with a call is a function without a name (#240).

use std::collections::{HashMap, HashSet};

use models::{Assignment, AssignmentKey, Callable, ParsedCallStatement, ParsedCallable, Scope};
use statix::strings::hash_text;
use tree_sitter::Node;

use super::{
    call_statements::collect_call_statements,
    ir::{build_callable, collect_local_assignments},
    package_constants::{OuterNames, hidden_names, unknown_value},
    shared::{node_text, operands},
};

/// The function and the calls of each package variable. `outer`: names of other
/// files, `own`: names with a text in this one.
pub(super) fn collect(
    root: Node,
    (code, file_path): (&str, &str),
    (outer, own): (&OuterNames, &HashSet<String>),
    assignments: &mut HashMap<AssignmentKey, Assignment>,
    callables: &mut Vec<ParsedCallable>,
    call_statements: &mut Vec<ParsedCallStatement>,
) {
    let declarations = operands(root).into_iter();
    let declarations = declarations.filter(|child| child.kind() == "var_declaration");
    // `var ( ... )` wraps its variables once more.
    let specs = declarations
        .flat_map(operands)
        .flat_map(|node| match node.kind() {
            "var_spec_list" => operands(node),
            _ => vec![node],
        });
    // Only a call or a composite literal can be one.
    let specs = specs.filter(|spec| node_text(*spec, code).contains(['(', '{']));
    for spec in specs {
        let at = spec.start_byte();
        let mut callable = build_callable(spec, code, file_path);
        callable.metadata = Callable {
            // The name that the shared code has for code outside of functions.
            name: "<module>()".to_string(),
            signature: format!("<module>@{at}()"),
            // Two variables can have the same text.
            hash: hash_text(&format!("{at}:{}", node_text(spec, code))),
            ..callable.metadata
        };
        let scope = Scope::Function(callable.metadata.signature.clone());
        let hidden = hidden_names(spec, code, outer, own).into_iter();
        assignments.extend(hidden.map(|name| unknown_value(&scope, &name)));
        collect_local_assignments(spec, code, &callable.metadata.signature, assignments);
        let before = call_statements.len();
        let of = (spec, false);
        collect_call_statements(of, code, &callable.metadata, assignments, call_statements);
        if call_statements.len() > before {
            callables.push(callable);
        }
    }
}
