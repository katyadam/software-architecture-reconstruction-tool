pub mod context_paths;
pub mod facts;
pub mod files;
pub mod local_ports;
pub mod login_calls;
pub mod pass1;
pub mod pass2;
pub mod pass3;
pub mod placeholders;
pub mod routes;

pub use files::{collect_files, collect_syntactic_records, third_party};
pub use pass1::dispatch_syntactic;
pub use pass2::{build_project_ir, build_project_ir_of};
pub use pass3::evaluate;
