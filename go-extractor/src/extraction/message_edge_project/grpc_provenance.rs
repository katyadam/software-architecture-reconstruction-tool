//! Drops gRPC producers whose service the project never proves. A field-name
//! guess (`r.redisClient.HGet` -> `RedisService/HGet`) is kept only when some
//! Go file constructs `New<S>Client(...)` or registers `Register<S>Server`.

use std::collections::HashSet;

use models::grpc_stubs::service_names::{service_of, simple_name, without_suffix};
use models::ir::language::Language;
use models::ir::project::TypedFileRecord;
use models::{CommunicationProtocol, MessageRole};

use super::grpc_stubs::RESOLVED;
use crate::extraction::grpc_message_edges::client_service_name;

/// Removes gRPC producers whose service has no proof in `files`.
pub(super) fn drop_unproven_producers(files: &mut [TypedFileRecord]) {
    let proven = proven_services(files);
    let proven: HashSet<&str> = proven.iter().map(|s| without_suffix(s)).collect();
    for file in files.iter_mut().filter(|f| f.language == Language::Go) {
        file.raw_message_edges.retain_mut(|edge| {
            if edge.protocol != CommunicationProtocol::Grpc {
                return true;
            }
            if let Some(found) = edge.destination.strip_prefix(RESOLVED) {
                edge.destination = found.to_string();
                return true;
            }
            edge.role != MessageRole::Producer
                || proven.contains(without_suffix(service_of(&edge.destination)))
        });
    }
}

/// Services registered as servers or constructed as clients in Go files.
pub(super) fn proven_services(files: &[TypedFileRecord]) -> HashSet<String> {
    let go = || files.iter().filter(|f| f.language == Language::Go);
    let registered = go()
        .flat_map(|f| &f.raw_message_edges)
        .filter(|e| e.protocol == CommunicationProtocol::Grpc && e.role == MessageRole::Consumer)
        .map(|e| simple_name(service_of(e.destination.trim_start_matches(RESOLVED))).to_string());
    let called = go()
        .flat_map(|f| &f.call_statements)
        .filter_map(|c| client_service_name(&format!("{}(", c.metadata.function_name)));
    let assigned = go()
        .flat_map(|f| f.assignments.values())
        .filter_map(|a| client_service_name(&a.value));
    registered
        .chain(called)
        .chain(assigned)
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use models::ir::project::TypedFileRecord;
    use models::{CommunicationProtocol, MessageRole};

    use crate::extraction::{extract_syntactic, identify, resolve_project_message_edges};

    fn file(code: &str, path: &str) -> TypedFileRecord {
        let record = extract_syntactic(code, path).expect("Go extraction should succeed");
        let mut typed = TypedFileRecord::from(record);
        identify(&mut typed);
        typed
    }

    /// gRPC producer destinations after project resolution.
    fn producers(files: &mut [TypedFileRecord]) -> Vec<String> {
        resolve_project_message_edges(files);
        files
            .iter()
            .flat_map(|f| &f.raw_message_edges)
            .filter(|e| e.protocol == CommunicationProtocol::Grpc)
            .filter(|e| e.role == MessageRole::Producer)
            .map(|e| e.destination.clone())
            .collect()
    }

    const SERVER: &str = r#"
package main
import "google.golang.org/grpc"
func listen(s *grpc.Server) {
    pb.RegisterUserServiceServer(s, &AuthServer{})
}
"#;

    #[test]
    fn stub_with_registered_server_is_kept() {
        let handler = r#"
package handlers
import pb "example/pb"
func Register(conn *Conn) {
    client := pb.NewUserServiceClient(conn)
    client.Register(ctx, req)
}
"#;
        let mut files = [
            file(handler, "gw/handlers/auth.go"),
            file(SERVER, "auth/main.go"),
        ];
        assert_eq!(producers(&mut files), vec!["UserService/Register"]);
    }

    #[test]
    fn redis_client_field_is_dropped() {
        let repo = r#"
package repositories
import "github.com/redis/go-redis/v9"
func (r *redisRepo) Get(ctx context.Context, key string) {
    r.redisClient.HGet(ctx, r.hash, key)
}
"#;
        let mut files = [file(repo, "read/repo.go"), file(SERVER, "auth/main.go")];
        assert!(producers(&mut files).is_empty());
    }

    #[test]
    fn field_with_constructor_elsewhere_is_kept() {
        let wiring = r#"
package app
import pb "example/pb"
func New(conn *Conn) *Handler {
    return &Handler{usersClient: pb.NewUsersServiceClient(conn)}
}
"#;
        let handler = r#"
package app
import pb "example/pb"
func (u *Handler) Create(ctx context.Context) {
    u.usersClient.CreateUser(ctx, &pb.CreateUserRequest{})
}
"#;
        let mut files = [file(wiring, "gw/app/new.go"), file(handler, "gw/app/h.go")];
        assert_eq!(producers(&mut files), vec!["UsersService/CreateUser"]);
    }

    #[test]
    fn service_suffix_is_optional() {
        let search = r#"
package search
import rate "example/rate"
func New(conn *Conn) *Server {
    return &Server{rateClient: rate.NewRateClient(conn)}
}
func (s *Server) Nearby(ctx context.Context) {
    s.rateClient.GetRates(ctx, req)
}
"#;
        let mut files = [file(search, "search/search.go")];
        assert_eq!(producers(&mut files), vec!["RateService/GetRates"]);
    }
}
