//! gRPC services that generated `.pb.go` files define. The files are not extracted.

use models::ir::syntax::{FileRecord, GrpcService};
use statix::grpc_services::definitions_record;

pub(super) const GENERATED_SUFFIX: &str = ".pb.go";
/// Field of the generated `grpc.ServiceDesc`.
const SERVICE_NAME: &str = "ServiceName:";

/// A record of the services in a generated file; `None` for any other file.
pub fn grpc_definitions(text: &str, file_path: &str) -> Option<FileRecord> {
    if !file_path.ends_with(GENERATED_SUFFIX) {
        return None;
    }
    let names = text.split(SERVICE_NAME).skip(1).filter_map(|rest| {
        let (name, _) = rest.trim_start().strip_prefix('"')?.split_once('"')?;
        Some(name.to_string())
    });
    let services = names.map(|full_name| GrpcService {
        full_name,
        language_packages: Default::default(),
    });
    definitions_record(services.collect(), file_path)
}
