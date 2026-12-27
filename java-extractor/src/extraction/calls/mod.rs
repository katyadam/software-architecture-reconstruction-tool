pub(in crate::extraction) mod declared_names;
pub mod evaluator;
pub mod extractor;

pub mod helper_calls;
pub(in crate::extraction) mod http_methods;
mod object_types;
mod related_methods;
mod source_span;
pub(crate) mod targets;
pub(in crate::extraction) mod type_inference;
