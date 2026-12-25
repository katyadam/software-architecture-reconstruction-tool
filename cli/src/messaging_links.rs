use models::grpc_stubs::service_names::{same_service, service_of, simple_name};
use models::{
    CommunicationProtocol, Endpoint, HttpMethod, MessageDestinationKind, MessageEdge, MessageRole,
    RestCall,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};

/// A single cross-module messaging dependency: a producer callable whose file changed
/// has a matching consumer callable in a different Maven module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagingLink {
    /// Source-relative path of the producer file (matches `ChangedElement.source_path`).
    pub producer_file: String,
    /// Source-relative path of the consumer file.
    pub consumer_file: String,
    /// Absolute path of the Maven module that owns the consumer file.
    pub consumer_module: PathBuf,
    /// Resolved topic / queue / exchange name.
    pub destination: String,
    /// Transport protocol.
    pub protocol: CommunicationProtocol,
    /// Only the text of an unknown destination value is equal.
    pub unresolved: bool,
}

impl MessagingLink {
    pub fn protocol_label(&self) -> &'static str {
        match self.protocol {
            CommunicationProtocol::Kafka => "kafka",
            CommunicationProtocol::RabbitMq => "rabbitmq",
            CommunicationProtocol::Grpc => "grpc",
            CommunicationProtocol::Http => "http",
        }
    }
}

/// Extracts all cross-module messaging links for `project_dir`.
///
/// Runs the full extraction pipeline (Passes 1-3, attribute and module resolution)
/// on all source files under `project_dir`, then matches producer edges to consumer
/// edges across different `module_roots`.
/// Returns only pairs where producer and consumer belong to different modules.
///
/// Returns an empty list (not an error) if no source files are found, extraction
/// fails, or fewer than two modules are given.
pub fn extract_messaging_links(
    project_dir: &Path,
    module_roots: &[PathBuf],
    quiet: bool,
) -> Vec<MessagingLink> {
    if module_roots.len() < 2 {
        return vec![];
    }
    let started = Instant::now();
    let agg = match crate::get_all_code_elements_with_progress(
        &project_dir.to_path_buf(),
        &HashMap::new(),
        false,
    ) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("[tia] messaging link extraction failed: {e}");
            return vec![];
        }
    };
    let mut links = match_cross_module_links(&agg.message_edges, project_dir, module_roots);
    links.extend(match_rest_links(
        &agg.restcalls,
        &agg.endpoints,
        project_dir,
        module_roots,
    ));
    sort_unique(&mut links);
    if !quiet {
        eprintln!(
            "[tia] messaging extraction: {} msg-edges + {} rest-calls -> {} cross-module links in {}ms",
            agg.message_edges.len(),
            agg.restcalls.len(),
            links.len(),
            started.elapsed().as_millis()
        );
    }
    links
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn match_rest_links(
    restcalls: &[RestCall],
    endpoints: &[Endpoint],
    project_dir: &Path,
    module_roots: &[PathBuf],
) -> Vec<MessagingLink> {
    let mut links: Vec<MessagingLink> = Vec::new();
    for endpoint in endpoints {
        let endpoint_module = module_for_file(&endpoint.file_path, project_dir, module_roots);
        for restcall in restcalls {
            if !http_methods_match(restcall.http_method, endpoint.http_method) {
                continue;
            }
            if !rest_uris_match(&restcall.target_uri, &endpoint.uri) {
                continue;
            }
            let caller_module = module_for_file(&restcall.file_path, project_dir, module_roots);
            if endpoint_module != caller_module {
                if let Some(cm) = caller_module {
                    let rel = |path: &str| relativize(path, project_dir);
                    links.push(MessagingLink {
                        producer_file: rel(&endpoint.file_path),
                        consumer_file: rel(&restcall.file_path),
                        consumer_module: cm.clone(),
                        destination: endpoint.uri.clone(),
                        protocol: CommunicationProtocol::Http,
                        unresolved: false,
                    });
                }
            }
        }
    }
    links
}

fn http_methods_match(caller: HttpMethod, endpoint: HttpMethod) -> bool {
    caller == HttpMethod::Unknown || endpoint == HttpMethod::Unknown || caller == endpoint
}

/// Returns true when the caller's target URI path matches the endpoint URI (possibly with
/// path-param templates like `{id}`).
fn rest_uris_match(caller_uri: &str, endpoint_uri: &str) -> bool {
    let caller_path = extract_uri_path(caller_uri);
    if normalize_path(caller_path) == normalize_path(endpoint_uri) {
        return true;
    }
    path_template_matches(endpoint_uri, caller_path)
}

/// Strips scheme and authority from a full URL, returning the path component.
/// `"http://svc:8080/api/orders"` -> `"/api/orders"`
/// `"/api/orders"` -> `"/api/orders"`
fn extract_uri_path(uri: &str) -> &str {
    let after_scheme = uri
        .strip_prefix("https://")
        .or_else(|| uri.strip_prefix("http://"))
        .unwrap_or(uri);
    if let Some(slash) = after_scheme.find('/') {
        &after_scheme[slash..]
    } else {
        "/"
    }
}

fn normalize_path(path: &str) -> String {
    let trimmed = path.trim_start_matches('/').trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_owned()
    } else {
        format!("/{trimmed}")
    }
}

/// Returns true when `template` path segments match `actual`, treating `{...}` segments as
/// wildcards. Both inputs may optionally start with `/`.
fn path_template_matches(template: &str, actual: &str) -> bool {
    let t_segs: Vec<_> = template.trim_matches('/').split('/').collect();
    let a_segs: Vec<_> = actual.trim_matches('/').split('/').collect();
    if t_segs.len() != a_segs.len() {
        return false;
    }
    t_segs
        .iter()
        .zip(a_segs.iter())
        .all(|(t, a)| (t.starts_with('{') && t.ends_with('}')) || t == a)
}

/// Sorts the links and keeps one per producer file, consumer file and destination.
fn sort_unique(links: &mut Vec<MessagingLink>) {
    // Stable sorts: a proven link comes before its unproven duplicate, which is dropped.
    links.sort_by_key(|link| link.unresolved);
    links.sort_by(|a, b| {
        (&a.producer_file, &a.consumer_file, &a.destination).cmp(&(
            &b.producer_file,
            &b.consumer_file,
            &b.destination,
        ))
    });
    links.dedup_by(|a, b| {
        a.producer_file == b.producer_file
            && a.consumer_file == b.consumer_file
            && a.destination == b.destination
    });
}

fn match_cross_module_links(
    edges: &[MessageEdge],
    project_dir: &Path,
    module_roots: &[PathBuf],
) -> Vec<MessagingLink> {
    let producers: Vec<_> = edges
        .iter()
        .filter(|e| e.role == MessageRole::Producer)
        .collect();
    let consumers: Vec<_> = edges
        .iter()
        .filter(|e| e.role == MessageRole::Consumer)
        .collect();
    let bindings: Vec<_> = edges
        .iter()
        .filter(|e| e.role == MessageRole::Binding)
        .collect();

    let mut links: Vec<MessagingLink> = Vec::new();

    for producer in &producers {
        let prod_module = module_for_file(&producer.file_path, project_dir, module_roots);

        // Direct match: Kafka topic, Queue, gRPC
        for consumer in &consumers {
            if let Some(proven) = edge_destinations_match(producer, consumer) {
                let cons_module = module_for_file(&consumer.file_path, project_dir, module_roots);
                if prod_module != cons_module {
                    if let Some(cm) = cons_module {
                        push_link(&mut links, producer, consumer, proven, cm, project_dir);
                    }
                }
            }
        }

        // RabbitMQ topology: producer -> binding -> consumer
        if producer.protocol == CommunicationProtocol::RabbitMq {
            for binding in &bindings {
                let Some(bound) = rabbitmq_producer_matches_binding(producer, binding) else {
                    continue;
                };
                for consumer in &consumers {
                    if consumer.protocol == CommunicationProtocol::RabbitMq
                        && let Some(consumed) = rabbitmq_binding_matches_consumer(binding, consumer)
                    {
                        let cons_module =
                            module_for_file(&consumer.file_path, project_dir, module_roots);
                        if prod_module != cons_module {
                            if let Some(cm) = cons_module {
                                push_link(
                                    &mut links,
                                    producer,
                                    consumer,
                                    bound && consumed,
                                    cm,
                                    project_dir,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    links
}

/// Whether a producer edge directly reaches a consumer edge by destination.
/// `Some(false)`: only the text of an unknown value is equal.
fn edge_destinations_match(producer: &MessageEdge, consumer: &MessageEdge) -> Option<bool> {
    if producer.protocol != consumer.protocol {
        return None;
    }
    if producer.destination_kind == MessageDestinationKind::GrpcService {
        return grpc_service_matches(&producer.destination, &consumer.destination).then_some(true);
    }
    producer.field(*producer.destination_kind.fields().first()?)?;
    producer.agreement_on_destination(consumer)
}

fn rabbitmq_producer_matches_binding(
    producer: &MessageEdge,
    binding: &MessageEdge,
) -> Option<bool> {
    let fields = MessageDestinationKind::ExchangeRoutingKey.fields();
    (binding.protocol == CommunicationProtocol::RabbitMq && producer.exchange.is_some())
        .then(|| producer.agreement_on(binding, fields))?
}

fn rabbitmq_binding_matches_consumer(
    binding: &MessageEdge,
    consumer: &MessageEdge,
) -> Option<bool> {
    binding.queue.as_ref()?;
    binding.agreement_on(consumer, MessageDestinationKind::Queue.fields())
}

fn grpc_service_matches(a: &str, b: &str) -> bool {
    let (a, b) = (service_of(a), service_of(b));
    same_service(a, b) && simple_name(a) == simple_name(b)
}

fn module_for_file<'a>(
    file_path: &str,
    project_dir: &Path,
    module_roots: &'a [PathBuf],
) -> Option<&'a PathBuf> {
    let abs = project_dir.join(file_path);
    module_roots
        .iter()
        .filter(|m| abs.starts_with(m.as_path()))
        .max_by_key(|m| m.components().count())
}

/// Strips `project_dir` prefix and normalizes path separators to `/`.
fn relativize(file_path: &str, project_dir: &Path) -> String {
    Path::new(file_path)
        .strip_prefix(project_dir)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| file_path.replace('\\', "/"))
}

fn push_link(
    links: &mut Vec<MessagingLink>,
    producer: &MessageEdge,
    consumer: &MessageEdge,
    proven: bool,
    consumer_module: &PathBuf,
    project_dir: &Path,
) {
    let rel = |path: &str| relativize(path, project_dir);
    links.push(MessagingLink {
        producer_file: rel(&producer.file_path),
        consumer_file: rel(&consumer.file_path),
        consumer_module: consumer_module.clone(),
        destination: producer.destination.clone(),
        protocol: producer.protocol.clone(),
        unresolved: !proven,
    });
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use models::{
        CommunicationProtocol, Endpoint, HttpMethod, MessageDestinationKind, MessageRole, RestCall,
    };

    fn make_edge(
        role: MessageRole,
        protocol: CommunicationProtocol,
        destination_kind: MessageDestinationKind,
        destination: &str,
        topic: Option<&str>,
        queue: Option<&str>,
        exchange: Option<&str>,
        routing_key: Option<&str>,
        file_path: &str,
    ) -> MessageEdge {
        MessageEdge {
            role,
            protocol,
            destination_kind,
            destination: destination.into(),
            topic: topic.map(str::to_owned),
            queue: queue.map(str::to_owned),
            exchange: exchange.map(str::to_owned),
            routing_key: routing_key.map(str::to_owned),
            handler: None,
            function_name: "fn".into(),
            function_hash: "hash".into(),
            call_arguments: vec![],
            file_path: file_path.into(),
            unresolved: vec![],
        }
    }

    #[test]
    fn kafka_cross_module_match() {
        let edges = vec![
            make_edge(
                MessageRole::Producer,
                CommunicationProtocol::Kafka,
                MessageDestinationKind::Topic,
                "order-events",
                Some("order-events"),
                None,
                None,
                None,
                "order-service/src/main/java/OrderPublisher.java",
            ),
            make_edge(
                MessageRole::Consumer,
                CommunicationProtocol::Kafka,
                MessageDestinationKind::Topic,
                "order-events",
                Some("order-events"),
                None,
                None,
                None,
                "payment-service/src/main/java/PaymentConsumer.java",
            ),
        ];
        let project = Path::new("/project");
        let modules = vec![
            PathBuf::from("/project/order-service"),
            PathBuf::from("/project/payment-service"),
        ];
        let links = match_cross_module_links(&edges, project, &modules);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].destination, "order-events");
        assert_eq!(
            links[0].producer_file,
            "order-service/src/main/java/OrderPublisher.java"
        );
        assert_eq!(
            links[0].consumer_file,
            "payment-service/src/main/java/PaymentConsumer.java"
        );
    }

    #[test]
    fn unknown_destination_is_marked() {
        let at = |role, file: &str| {
            let mut edge = make_edge(
                role,
                CommunicationProtocol::Kafka,
                MessageDestinationKind::Topic,
                "getenv(T)",
                Some("getenv(T)"),
                None,
                None,
                None,
                file,
            );
            edge.unresolved.push(models::UnresolvedField {
                field: models::DestinationField::Topic,
                definition: None,
                guess: false,
            });
            edge
        };
        let edges = [
            at(MessageRole::Producer, "a/P.java"),
            at(MessageRole::Consumer, "b/C.java"),
        ];
        let modules = [PathBuf::from("/p/a"), PathBuf::from("/p/b")];
        let links = match_cross_module_links(&edges, Path::new("/p"), &modules);
        assert_eq!(links.len(), 1);
        assert!(links[0].unresolved);
    }

    #[test]
    fn same_module_not_matched() {
        let edges = vec![
            make_edge(
                MessageRole::Producer,
                CommunicationProtocol::Kafka,
                MessageDestinationKind::Topic,
                "events",
                Some("events"),
                None,
                None,
                None,
                "service-a/src/Producer.java",
            ),
            make_edge(
                MessageRole::Consumer,
                CommunicationProtocol::Kafka,
                MessageDestinationKind::Topic,
                "events",
                Some("events"),
                None,
                None,
                None,
                "service-a/src/Consumer.java",
            ),
        ];
        let project = Path::new("/project");
        let modules = vec![
            PathBuf::from("/project/service-a"),
            PathBuf::from("/project/service-b"),
        ];
        let links = match_cross_module_links(&edges, project, &modules);
        assert!(links.is_empty(), "same-module pair must be filtered out");
    }

    #[test]
    fn topic_mismatch_not_matched() {
        let edges = vec![
            make_edge(
                MessageRole::Producer,
                CommunicationProtocol::Kafka,
                MessageDestinationKind::Topic,
                "topic-a",
                Some("topic-a"),
                None,
                None,
                None,
                "svc-a/Producer.java",
            ),
            make_edge(
                MessageRole::Consumer,
                CommunicationProtocol::Kafka,
                MessageDestinationKind::Topic,
                "topic-b",
                Some("topic-b"),
                None,
                None,
                None,
                "svc-b/Consumer.java",
            ),
        ];
        let project = Path::new("/p");
        let modules = vec![PathBuf::from("/p/svc-a"), PathBuf::from("/p/svc-b")];
        let links = match_cross_module_links(&edges, project, &modules);
        assert!(links.is_empty());
    }

    #[test]
    fn rabbitmq_binding_routes_producer_to_consumer() {
        let edges = vec![
            make_edge(
                MessageRole::Producer,
                CommunicationProtocol::RabbitMq,
                MessageDestinationKind::ExchangeRoutingKey,
                "orders.exchange/created",
                None,
                None,
                Some("orders.exchange"),
                Some("created"),
                "svc-a/OrderPublisher.java",
            ),
            make_edge(
                MessageRole::Binding,
                CommunicationProtocol::RabbitMq,
                MessageDestinationKind::Queue,
                "orders.exchange/created",
                None,
                Some("billing-queue"),
                Some("orders.exchange"),
                Some("created"),
                "svc-b/BillingConfig.java",
            ),
            make_edge(
                MessageRole::Consumer,
                CommunicationProtocol::RabbitMq,
                MessageDestinationKind::Queue,
                "billing-queue",
                None,
                Some("billing-queue"),
                None,
                None,
                "svc-b/BillingListener.java",
            ),
        ];
        let project = Path::new("/p");
        let modules = vec![PathBuf::from("/p/svc-a"), PathBuf::from("/p/svc-b")];
        let links = match_cross_module_links(&edges, project, &modules);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].producer_file, "svc-a/OrderPublisher.java");
        assert_eq!(links[0].consumer_file, "svc-b/BillingListener.java");
    }

    #[test]
    fn rabbitmq_binding_queue_mismatch_not_matched() {
        let edges = vec![
            make_edge(
                MessageRole::Producer,
                CommunicationProtocol::RabbitMq,
                MessageDestinationKind::ExchangeRoutingKey,
                "ex/key",
                None,
                None,
                Some("ex"),
                Some("key"),
                "svc-a/Producer.java",
            ),
            make_edge(
                MessageRole::Binding,
                CommunicationProtocol::RabbitMq,
                MessageDestinationKind::Queue,
                "ex/key",
                None,
                Some("queue-x"),
                Some("ex"),
                Some("key"),
                "svc-b/Config.java",
            ),
            make_edge(
                MessageRole::Consumer,
                CommunicationProtocol::RabbitMq,
                MessageDestinationKind::Queue,
                "queue-y",
                None,
                Some("queue-y"),
                None,
                None,
                "svc-b/Listener.java",
            ),
        ];
        let project = Path::new("/p");
        let modules = vec![PathBuf::from("/p/svc-a"), PathBuf::from("/p/svc-b")];
        let links = match_cross_module_links(&edges, project, &modules);
        assert!(
            links.is_empty(),
            "binding queue mismatch must not produce a link"
        );
    }

    fn make_restcall(target_uri: &str, method: HttpMethod, file_path: &str) -> RestCall {
        RestCall {
            function_name: "fn".into(),
            function_hash: "hash".into(),
            call_arguments: vec![],
            http_method: method,
            target_uri: target_uri.into(),
            file_path: file_path.into(),
            ..Default::default()
        }
    }

    fn make_endpoint(uri: &str, method: HttpMethod, file_path: &str) -> Endpoint {
        Endpoint {
            function_name: "fn".into(),
            function_hash: "hash".into(),
            http_method: method,
            parameters: vec![],
            uri: uri.into(),
            file_path: file_path.into(),
            router_variable: None,
            ..Default::default()
        }
    }

    #[test]
    fn rest_caller_matches_endpoint_in_other_module() {
        let restcalls = vec![make_restcall(
            "http://payment-service:8080/api/payments",
            HttpMethod::POST,
            "order-service/src/main/java/OrderClient.java",
        )];
        let endpoints = vec![make_endpoint(
            "/api/payments",
            HttpMethod::POST,
            "payment-service/src/main/java/PaymentController.java",
        )];
        let project = Path::new("/project");
        let modules = vec![
            PathBuf::from("/project/order-service"),
            PathBuf::from("/project/payment-service"),
        ];
        let links = match_rest_links(&restcalls, &endpoints, project, &modules);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].protocol, CommunicationProtocol::Http);
        assert_eq!(links[0].destination, "/api/payments");
        // Endpoint is the producer: a change to the endpoint selects the caller module's tests.
        assert_eq!(
            links[0].producer_file,
            "payment-service/src/main/java/PaymentController.java"
        );
        assert_eq!(
            links[0].consumer_file,
            "order-service/src/main/java/OrderClient.java"
        );
        assert_eq!(
            links[0].consumer_module,
            PathBuf::from("/project/order-service")
        );
    }

    #[test]
    fn rest_path_template_matches() {
        let restcalls = vec![make_restcall(
            "http://svc-b/api/orders/42",
            HttpMethod::GET,
            "svc-a/Client.java",
        )];
        let endpoints = vec![make_endpoint(
            "/api/orders/{id}",
            HttpMethod::GET,
            "svc-b/OrderController.java",
        )];
        let project = Path::new("/p");
        let modules = vec![PathBuf::from("/p/svc-a"), PathBuf::from("/p/svc-b")];
        let links = match_rest_links(&restcalls, &endpoints, project, &modules);
        assert_eq!(links.len(), 1, "template param must match concrete segment");
    }

    #[test]
    fn rest_method_mismatch_not_matched() {
        let restcalls = vec![make_restcall(
            "http://svc-b/api/payments",
            HttpMethod::GET,
            "svc-a/Client.java",
        )];
        let endpoints = vec![make_endpoint(
            "/api/payments",
            HttpMethod::POST,
            "svc-b/Controller.java",
        )];
        let project = Path::new("/p");
        let modules = vec![PathBuf::from("/p/svc-a"), PathBuf::from("/p/svc-b")];
        let links = match_rest_links(&restcalls, &endpoints, project, &modules);
        assert!(links.is_empty(), "method mismatch must not produce a link");
    }

    #[test]
    fn rest_same_module_not_matched() {
        let restcalls = vec![make_restcall(
            "http://svc-a/api/internal",
            HttpMethod::GET,
            "svc-a/InternalClient.java",
        )];
        let endpoints = vec![make_endpoint(
            "/api/internal",
            HttpMethod::GET,
            "svc-a/InternalController.java",
        )];
        let project = Path::new("/p");
        let modules = vec![PathBuf::from("/p/svc-a"), PathBuf::from("/p/svc-b")];
        let links = match_rest_links(&restcalls, &endpoints, project, &modules);
        assert!(
            links.is_empty(),
            "same-module REST pair must be filtered out"
        );
    }

    #[test]
    fn uri_path_extraction() {
        assert_eq!(
            extract_uri_path("http://svc:8080/api/orders"),
            "/api/orders"
        );
        assert_eq!(
            extract_uri_path("https://svc/api/v1/items"),
            "/api/v1/items"
        );
        assert_eq!(extract_uri_path("/api/orders"), "/api/orders");
        assert_eq!(extract_uri_path("http://svc"), "/");
    }

    #[test]
    fn path_template_matching() {
        assert!(path_template_matches("/api/orders/{id}", "/api/orders/42"));
        assert!(path_template_matches(
            "/api/{svc}/items/{id}",
            "/api/shop/items/7"
        ));
        assert!(!path_template_matches(
            "/api/orders/{id}",
            "/api/payments/42"
        ));
        assert!(!path_template_matches(
            "/api/orders/{id}",
            "/api/orders/42/detail"
        ));
    }

    #[test]
    fn unknown_http_method_matches_any_endpoint() {
        let restcalls = vec![make_restcall(
            "http://svc-b/api/payments",
            HttpMethod::Unknown,
            "svc-a/Client.java",
        )];
        let endpoints = vec![make_endpoint(
            "/api/payments",
            HttpMethod::POST,
            "svc-b/Controller.java",
        )];
        let project = Path::new("/p");
        let modules = vec![PathBuf::from("/p/svc-a"), PathBuf::from("/p/svc-b")];
        let links = match_rest_links(&restcalls, &endpoints, project, &modules);
        assert_eq!(
            links.len(),
            1,
            "Unknown caller method must match any endpoint method"
        );
    }

    #[test]
    fn grpc_service_names_differing_only_by_suffix_do_not_match() {
        assert!(
            !grpc_service_matches("FooService/Method", "Foo/Method"),
            "FooService and Foo are different services"
        );
        assert!(
            grpc_service_matches("OrderService/Get", "OrderService/Create"),
            "same service, different methods must match"
        );
        assert!(
            grpc_service_matches("a.OrderService/Get", "OrderService")
                && !grpc_service_matches("a.OrderService/Get", "b.OrderService"),
            "a package counts only if both sides have one"
        );
        assert!(
            !grpc_service_matches("", ""),
            "unresolved (empty) gRPC destinations must not match"
        );
    }
}
