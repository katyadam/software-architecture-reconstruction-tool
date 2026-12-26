//! Parses Python into the neutral statements and expressions of `models::ir::ast`.

mod bindings;
mod branches;
mod callables;
mod choices;
mod expressions;
mod statements;
mod texts;
mod walrus;

pub use callables::parse_python_module_body;
pub(crate) use callables::{find_function_nodes, parse_callable_parameters, parse_python_function};
pub use expressions::{AWAIT_CALL, ENTERED, KEYWORD, parse_expression};
pub use texts::parse_text;

pub(super) use bindings::{bind, bind_unknown, bound_names};
pub(super) use expressions::parse_expr;
pub(super) use statements::{OWN_BREAKS, parse_block};
pub(super) use walrus::{Side, bound_before, bound_if};
