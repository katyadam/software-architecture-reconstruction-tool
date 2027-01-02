use std::path::Path;

use super::{extract_syntactic, identify, resolve_project_message_edges, should_extract_file};

#[test]
fn extracts_train_ticket_routes_and_exchange_calls() {
    let code = r#"
const basePath = "/api/v1/stationservice"

func NewRouter() {
    mux := http.NewServeMux()
    mux.HandleFunc("GET "+basePath+"/stations", handler)
}

func handler() {}

const routeServiceName = "ts-route-service"

func (c *RouteClient) RoutesBetween(start, end string) {
    path := "/api/v1/routeservice/routes/" + url.PathEscape(start) + "/" + url.PathEscape(end)
    _ = c.transport.exchange(ctx, routeServiceName, http.MethodGet, path, nil, &response)
}
"#;

    let record = extract_syntactic(code, "router.go").expect("Go extraction should succeed");
    assert_eq!(record.endpoints.len(), 1);
    assert_eq!(record.endpoints[0].uri, "/api/v1/stationservice/stations");
    assert_eq!(record.call_statements.len(), 5);
    assert!(
        record
            .assignments
            .values()
            .any(|assignment| assignment.variable_name == "path"
                && assignment.value == "/api/v1/routeservice/routes/{start}/{end}")
    );

    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    assert_eq!(typed.raw_restcalls.len(), 1);
    assert_eq!(
        typed.raw_restcalls[0].target_uri,
        "http://ts-route-service/api/v1/routeservice/routes/{start}/{end}"
    );
}

#[test]
fn extracts_gorilla_and_direct_http_calls() {
    let code = r#"
func UpdatePaymentStatus() {}

func Router() {
    r.HandleFunc("/payment/{order_id}", UpdatePaymentStatus).Methods("POST")
}

func invoke(url string) {
    req, err := http.NewRequest(http.MethodPost, url+"/ship-order", nil)
    _ = err
    _ = req
}
"#;

    let record = extract_syntactic(code, "router.go").expect("Go extraction should succeed");
    assert_eq!(record.endpoints.len(), 1);
    assert_eq!(record.endpoints[0].uri, "/payment/{order_id}");

    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    assert_eq!(typed.raw_restcalls.len(), 1);
    assert_eq!(typed.raw_restcalls[0].target_uri, "url/ship-order");
}

#[test]
fn extracts_chi_routes() {
    let code = r#"
package main

import "net/http"

func broker(http.ResponseWriter, *http.Request) {}
func submit(http.ResponseWriter, *http.Request) {}
func dynamic(http.ResponseWriter, *http.Request) {}

func routes() http.Handler {
    mux := chi.NewRouter()
    mux.Get("/status", dynamic)
    mux.Head("/status", dynamic)
    mux.Options("/status", dynamic)
    mux.Post("/", broker)
    mux.Post("/handle", submit)
    mux.Method("DELETE", "/items/{id}", http.HandlerFunc(dynamic))
    return mux
}
"#;

    let record = extract_syntactic(code, "routes.go").expect("Go extraction should succeed");
    assert_eq!(record.endpoints.len(), 6);
    assert!(
        record
            .endpoints
            .iter()
            .any(|e| { e.uri == "/status" && e.http_method == models::HttpMethod::GET })
    );
    assert!(
        record
            .endpoints
            .iter()
            .any(|e| e.uri == "/" && e.http_method == models::HttpMethod::POST)
    );
    assert!(
        record
            .endpoints
            .iter()
            .any(|e| e.uri == "/handle" && e.http_method == models::HttpMethod::POST)
    );
    assert!(
        record
            .endpoints
            .iter()
            .any(|e| e.uri == "/items/{id}" && e.http_method == models::HttpMethod::DELETE)
    );
    assert!(
        record
            .endpoints
            .iter()
            .any(|e| e.uri == "/status" && e.http_method == models::HttpMethod::HEAD)
    );
    assert!(
        record
            .endpoints
            .iter()
            .any(|e| e.uri == "/status" && e.http_method == models::HttpMethod::OPTIONS)
    );

    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    assert!(
        typed.raw_restcalls.is_empty(),
        "route registrations must not become outgoing REST calls: {:?}",
        typed.raw_restcalls
    );
}

#[test]
fn extracts_serve_mux_handle_and_client_methods() {
    let code = r#"
package main

import (
    "fmt"
    "net/http"
)

func httpGetProduct() http.HandlerFunc {
    return func(w http.ResponseWriter, r *http.Request) {}
}

func routes() {
    mux := http.NewServeMux()
    mux.Handle("/get-product", httpGetProduct())
}

type RestClient struct {
    restClient *http.Client
    ProductCatalogService string
}

func (c *RestClient) GetProduct(productID string) {
    url := fmt.Sprintf("http://%s/%s?product_id=%s", c.ProductCatalogService, "get-product", productID)
    _, _ = c.restClient.Get(url)
}
"#;

    let record = extract_syntactic(code, "sample.go").expect("Go extraction should succeed");
    assert!(record.endpoints.iter().any(|e| e.uri == "/get-product"));

    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    assert!(
        typed
            .raw_restcalls
            .iter()
            .any(|call| call.target_uri.contains("/get-product?product_id="))
    );
}

#[test]
fn extracts_gin_routes() {
    let code = r#"
package main

func checkout() {}

func startRest() {
    router := gin.Default()
    router.POST("/checkout", checkout)
}
"#;

    let record = extract_syntactic(code, "gin.go").expect("Go extraction should succeed");
    assert!(
        record
            .endpoints
            .iter()
            .any(|e| e.uri == "/checkout" && e.http_method == models::HttpMethod::POST)
    );
}

#[test]
fn extracts_rabbitmq_and_kafka_message_edges() {
    let code = r#"
package messaging

import (
    "os"
    "github.com/segmentio/kafka-go"
    "github.com/IBM/sarama"
    amqp "github.com/rabbitmq/amqp091-go"
)

func publish(ctx any, writer any, producer any, syncProducer any, client any, channel any) {
    _ = writer.WriteMessages(ctx, kafka.Message{Topic: "segment.out"})
    _ = producer.Produce(&ckafka.Message{TopicPartition: ckafka.TopicPartition{Topic: strPtr("confluent.out")}}, nil)
    _ = syncProducer.SendMessage(&sarama.ProducerMessage{Topic: "sarama.out"})
    _ = client.Produce(ctx, &kgo.Record{Topic: "franz.out"})
    _ = channel.Publish("events", "rabbit.out", false, false, amqp.Publishing{})
    _ = channel.QueueDeclare("billing", true, false, false, false, nil)
    _ = channel.QueueBind("billing", "created", "events", false, nil)
}

func publishAsync(asyncProducer any) {
    asyncProducer.Input() <- &sarama.ProducerMessage{Topic: "sarama.async.out"}
}

func consume(reader any, consumer any, partitionConsumer any, group any, channel any) {
    _ = kafka.NewReader(kafka.ReaderConfig{Topic: "segment.in"})
    _ = consumer.SubscribeTopics([]string{"confluent.in", "confluent.retry"}, nil)
    _, _ = partitionConsumer.ConsumePartition("sarama.in", 0, 0)
    _ = group.Consume(ctx, []string{"sarama.group.in"}, handler)
    _ = kgo.SeedTopics("franz.in")
    _, _ = channel.Consume("billing", "", false, false, false, false, nil)
}

func resolveVariables(ctx any, writer any, channel any) {
    topic := "orders.created"
    msg := kafka.Message{Topic: topic}
    exchange := "orders"
    routingKey := "created"
    _ = writer.WriteMessages(ctx, msg)
    _ = channel.Publish(exchange, routingKey, false, false, amqp.Publishing{})
}

func wrapperTopics(ctx any, client any) {
    topic := os.Getenv("PAYMENT_SUCCEEDED_TOPIC")
    _ = client.Producer(nil, ctx, topic, "key")
    _ = client.Consumer(topic, "group", handler)
}

func orderedWrapperTopics(ctx any, client any) {
    topic := os.Getenv("PAYMENT_CREATED_TOPIC")
    _ = client.Producer(nil, ctx, topic, "key")
    topic = os.Getenv("PAYMENT_SUCCEEDED_TOPIC")
    _ = client.Producer(nil, ctx, topic, "key")
}

func sharedKafkaWrappers(ctx any) {
    topic := "ORDER_CREATED_TOPIC"
    kafka.Publish(nil, nil, "OrderCreated", topic)
    kafka.RegisterConsumer(topic, nil)
}

func sharedKafkaConfigWrappers(ctx any) {
    kafka.Publish(nil, nil, "OrderCreated", config.AppConfig.KafkaOrderTopic)
    kafka.RegisterConsumer(config.KafkaOrderTopic, nil)
}
"#;

    let record = extract_syntactic(code, "messaging.go").expect("Go extraction should succeed");
    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);

    let has_edge = |protocol, role, destination: &str| {
        typed.raw_message_edges.iter().any(|edge| {
            edge.protocol == protocol && edge.role == role && edge.destination == destination
        })
    };

    for destination in [
        "segment.out",
        "confluent.out",
        "sarama.out",
        "sarama.async.out",
        "franz.out",
    ] {
        assert!(has_edge(
            models::CommunicationProtocol::Kafka,
            models::MessageRole::Producer,
            destination
        ));
    }
    assert!(
        !has_edge(
            models::CommunicationProtocol::Kafka,
            models::MessageRole::Producer,
            "ctx"
        ),
        "context arguments must not become Kafka topics"
    );
    assert!(has_edge(
        models::CommunicationProtocol::Kafka,
        models::MessageRole::Producer,
        "orders.created"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::RabbitMq,
        models::MessageRole::Producer,
        "orders:created"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::Kafka,
        models::MessageRole::Producer,
        "PAYMENT_SUCCEEDED_TOPIC"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::Kafka,
        models::MessageRole::Producer,
        "PAYMENT_CREATED_TOPIC"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::Kafka,
        models::MessageRole::Producer,
        "ORDER_CREATED_TOPIC"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::Kafka,
        models::MessageRole::Consumer,
        "ORDER_CREATED_TOPIC"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::Kafka,
        models::MessageRole::Producer,
        "KafkaOrderTopic"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::Kafka,
        models::MessageRole::Consumer,
        "KafkaOrderTopic"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::Kafka,
        models::MessageRole::Consumer,
        "PAYMENT_SUCCEEDED_TOPIC"
    ));
    for destination in [
        "segment.in",
        "confluent.in",
        "confluent.retry",
        "sarama.in",
        "sarama.group.in",
        "franz.in",
    ] {
        assert!(has_edge(
            models::CommunicationProtocol::Kafka,
            models::MessageRole::Consumer,
            destination
        ));
    }
    assert!(has_edge(
        models::CommunicationProtocol::RabbitMq,
        models::MessageRole::Producer,
        "events:rabbit.out"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::RabbitMq,
        models::MessageRole::QueueDeclaration,
        "billing"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::RabbitMq,
        models::MessageRole::Binding,
        "events:created"
    ));
    assert!(has_edge(
        models::CommunicationProtocol::RabbitMq,
        models::MessageRole::Consumer,
        "billing"
    ));
}

#[test]
fn extracts_rabbitmq_bindings_from_shared_channel_packages() {
    let code = r#"
package consumer

func consume(channel any) {
    channel.QueueDeclare(
        "inventory_queue", // queue name
        true, false, false, false, nil,
    )
    channel.QueueBind(
        "inventory_queue", // queue name
        "", // fanout routing key
        "order_created", // exchange name
        false, nil,
    )
}
"#;

    let record = extract_syntactic(code, "consumer.go").expect("Go extraction should succeed");
    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);

    assert!(typed.raw_message_edges.iter().any(|edge| {
        edge.protocol == models::CommunicationProtocol::RabbitMq
            && edge.role == models::MessageRole::Binding
            && edge.exchange.as_deref() == Some("\"order_created\"")
            && edge.routing_key.is_none()
    }));
}

#[test]
fn handles_self_referential_selector_assignments() {
    let code = r#"
package main

func readJSON(w any, r any) {
    r.Body = http.MaxBytesReader(w, r.Body, int64(1024))
    _ = json.NewDecoder(r.Body)
}
"#;

    let record = extract_syntactic(code, "handler.go").expect("Go extraction should succeed");
    assert!(
        record
            .call_statements
            .iter()
            .any(|call| call.metadata.function_name == "json.NewDecoder"),
        "calls: {:?}",
        record.call_statements
    );
}

#[test]
fn resolves_service_hosts_from_init_assignments() {
    let code = r#"
package main

import (
    "fmt"
    "net/http"
)

const PRODUCT_CATALOG_SERVICE_ADDR = "PRODUCT_CATALOG_SERVICE_ADDR"

var defaultServiceName = map[string]string{
    PRODUCT_CATALOG_SERVICE_ADDR: "product-catalog-service",
}

type RestClient struct {
    restClient *http.Client
    ProductCatalogService string
}

var client = &RestClient{}

func resolveEndpoint(serviceEnv string, port int) string {
    serviceHost := defaultServiceName[serviceEnv]
    service := fmt.Sprintf("%s:%d", serviceHost, port)
    return service
}

func init() {
    client.ProductCatalogService = resolveEndpoint(PRODUCT_CATALOG_SERVICE_ADDR, 60000)
}

func (c *RestClient) GetProduct(productID string) {
    url := fmt.Sprintf("http://%s/%s?product_id=%s", c.ProductCatalogService, "get-product", productID)
    _, _ = c.restClient.Get(url)
}
"#;

    let record = extract_syntactic(code, "sample.go").expect("Go extraction should succeed");
    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    let uris = typed
        .raw_restcalls
        .iter()
        .map(|call| call.target_uri.clone())
        .collect::<Vec<_>>();
    assert!(
        uris.iter().any(|uri| {
            uri == "http://product-catalog-service:60000/get-product?product_id=productID"
        }),
        "resolved URIs: {uris:?}"
    );
}

#[test]
fn preserves_literal_path_segments_when_resolving_selector_hosts() {
    let code = r#"
package main

import (
    "fmt"
    "net/http"
)

const CART_SERVICE_ADDR = "CART_SERVICE_ADDR"

var defaultServiceName = map[string]string{
    CART_SERVICE_ADDR: "cart-service",
}

type RestClient struct {
    restClient *http.Client
    CartService string
}

var client = &RestClient{}

func getService(serviceEnv string, port int) string {
    serviceHost := defaultServiceName[serviceEnv]
    return fmt.Sprintf("%s:%d", serviceHost, port)
}

func init() {
    client.CartService = getService(CART_SERVICE_ADDR, 60000)
}

func (c *RestClient) GetCart(user_id string) {
    url := fmt.Sprintf("http://%s/%s/user_id/%s", c.CartService, "cart", user_id)
    request, _ := http.NewRequest("GET", url, nil)
    _, _ = c.restClient.Do(request)
    cart := &pb.Cart{}
    _ = cart
}
"#;

    let record = extract_syntactic(code, "sample.go").expect("Go extraction should succeed");
    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    let uris = typed
        .raw_restcalls
        .iter()
        .map(|call| call.target_uri.clone())
        .collect::<Vec<_>>();
    assert!(
        uris.iter()
            .any(|uri| { uri == "http://cart-service:60000/cart/user_id/user_id" }),
        "resolved URIs: {uris:?}"
    );
}

#[test]
fn extracts_multiple_rest_client_calls() {
    let code = r#"
package main

import (
    "bytes"
    "fmt"
    "net/http"
)

const (
    CART_SERVICE_ADDR = "CART_SERVICE_ADDR"
    PRODUCT_CATALOG_SERVICE_ADDR = "PRODUCT_CATALOG_SERVICE_ADDR"
    PAYMENT_SERVICE_ADDR = "PAYMENT_SERVICE_ADDR"
)

var defaultServiceName = map[string]string{
    CART_SERVICE_ADDR: "cart-service",
    PRODUCT_CATALOG_SERVICE_ADDR: "product-catalog-service",
    PAYMENT_SERVICE_ADDR: "payment-service",
}

type RestClient struct {
    restClient *http.Client
    CartService string
    ProductCatalogService string
    Paymentservice string
}

var client = NewRestClient()

func NewRestClient() *RestClient {
    return &RestClient{restClient: &http.Client{}}
}

func getService(serviceEnv string, port int) string {
    serviceHost := defaultServiceName[serviceEnv]
    return fmt.Sprintf("%s:%d", serviceHost, port)
}

func init() {
    client.CartService = getService(CART_SERVICE_ADDR, 60000)
    client.ProductCatalogService = getService(PRODUCT_CATALOG_SERVICE_ADDR, 60000)
    client.Paymentservice = getService(PAYMENT_SERVICE_ADDR, 60000)
}

func (c *RestClient) GetProduct(productID string) {
    url := fmt.Sprintf("http://%s/%s?product_id=%s", c.ProductCatalogService, "get-product", productID)
    _, _ = c.restClient.Get(url)
}

func (c *RestClient) GetCart(userID string) {
    url := fmt.Sprintf("http://%s/%s/user_id/%s", c.CartService, "cart", userID)
    request, _ := http.NewRequest("GET", url, nil)
    _, _ = c.restClient.Do(request)
}

func (c *RestClient) charge(data []byte) {
    url := fmt.Sprintf("http://%s/%s", c.Paymentservice, "charge")
    _, _ = c.restClient.Post(url, "application/json", bytes.NewBuffer(data))
}
"#;

    let record = extract_syntactic(code, "sample.go").expect("Go extraction should succeed");
    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    let uris = typed
        .raw_restcalls
        .iter()
        .map(|call| call.target_uri.clone())
        .collect::<Vec<_>>();
    assert!(
        uris.contains(
            &"http://product-catalog-service:60000/get-product?product_id=productID".to_string()
        ),
        "resolved URIs: {uris:?}"
    );
    assert!(
        uris.contains(&"http://cart-service:60000/cart/user_id/userID".to_string()),
        "resolved URIs: {uris:?}"
    );
    assert!(
        uris.contains(&"http://payment-service:60000/charge".to_string()),
        "resolved URIs: {uris:?}"
    );
}

#[test]
fn resolves_constructor_initialized_receiver_fields() {
    let code = r#"
package main

import (
    "fmt"
    "net/http"
)

type Client struct {
    hostURL string
}

func NewCustomerClient() *Client {
    return &Client{
        hostURL: config.AppConfig.CustomerServiceEndpoint,
    }
}

func (c *Client) GetBasketItems(customerID string) {
    resp, _ := http.Get(c.hostURL + fmt.Sprintf("/customers/%v/basketItems", customerID))
    _ = resp
}
"#;

    let record = extract_syntactic(code, "customer_http_client.go")
        .expect("customer_http_client.go should parse");
    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);

    let uris = typed
        .raw_restcalls
        .iter()
        .map(|call| call.target_uri.clone())
        .collect::<Vec<_>>();
    assert!(
        uris.contains(
            &"config.AppConfig.CustomerServiceEndpoint/customers/customerID/basketItems"
                .to_string()
        ),
        "resolved URIs: {uris:?}"
    );
}

#[test]
fn does_not_treat_regular_delete_method_calls_as_endpoints() {
    let code = r#"
package api

import "net/http"

const basePath = "/api/v1/stationservice"

func NewRouter(stations *Service) http.Handler {
    mux := http.NewServeMux()
    mux.HandleFunc("DELETE "+basePath+"/stations/{stationsId}", func(writer http.ResponseWriter, request *http.Request) {
        _ = stations.Delete(request.Context(), request.PathValue("stationsId"))
    })
    return mux
}
"#;

    let record = extract_syntactic(code, "router.go").expect("Go extraction should succeed");
    assert_eq!(record.endpoints.len(), 1);
    assert_eq!(
        record.endpoints[0].uri,
        "/api/v1/stationservice/stations/{stationsId}"
    );
}

#[test]
fn skips_generated_go_files() {
    assert!(!should_extract_file(Path::new("service.pb.go")));
    assert!(!should_extract_file(Path::new("service_grpc.pb.go")));
    assert!(!should_extract_file(Path::new("gen/thriftgo/client.go")));
    assert!(!should_extract_file(Path::new("service_test.go")));
    assert!(!should_extract_file(Path::new(
        "internal/pkg/test/helper.go"
    )));
    assert!(should_extract_file(Path::new("service.go")));
}

#[test]
fn uses_import_and_receiver_provenance_for_rest_operations() {
    let code = r#"
package api

import (
    nethttp "net/http"
    "github.com/go-chi/chi/v5"
)

func listItems(nethttp.ResponseWriter, *nethttp.Request) {}

func routes() {
    router := chi.NewRouter()
    router.Get("/items", listItems)
}

func load() {
    store.Get("/cache", listItems)
    _, _ = nethttp.Get("http://inventory-service/items")
}
"#;

    let record = extract_syntactic(code, "api/routes.go").expect("Go extraction should succeed");
    assert_eq!(record.imports.len(), 2);
    assert_eq!(record.endpoints.len(), 1);
    assert_eq!(record.endpoints[0].uri, "/items");

    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    assert_eq!(typed.raw_restcalls.len(), 1);
    assert_eq!(
        typed.raw_restcalls[0].target_uri,
        "http://inventory-service/items"
    );
}

fn single_endpoint(code: &str) -> models::Endpoint {
    let record = extract_syntactic(code, "x.go").expect("Go extraction should succeed");
    assert_eq!(record.endpoints.len(), 1, "{:?}", record.endpoints);
    record.endpoints.into_iter().next().expect("one endpoint")
}

#[test]
fn go_chi_endpoint_records_router_and_function() {
    let endpoint = single_endpoint(
        r#"
package main

func routes() http.Handler { r := chi.NewRouter(); r.Get("/status", h); return r }
"#,
    );
    assert_eq!(endpoint.uri, "/status");
    assert_eq!(endpoint.http_method, models::HttpMethod::GET);
    assert_eq!(endpoint.router_variable.as_deref(), Some("r"));
    assert_eq!(endpoint.enclosing_function.as_deref(), Some("routes"));
}

#[test]
fn go_method_endpoint_records_bare_function_name() {
    let endpoint = single_endpoint(
        r#"
package main

import "net/http"

func (s *Server) register() { mux := http.NewServeMux(); mux.HandleFunc("GET /items", s.list) }
"#,
    );
    assert_eq!(endpoint.uri, "/items");
    assert_eq!(endpoint.http_method, models::HttpMethod::GET);
    assert_eq!(endpoint.router_variable.as_deref(), Some("mux"));
    assert_eq!(endpoint.enclosing_function.as_deref(), Some("register"));
}

#[test]
fn go_gorilla_endpoint_records_inner_receiver() {
    let endpoint = single_endpoint(
        r#"
package main

import "github.com/gorilla/mux"

func setup(r *mux.Router) { r.HandleFunc("/pay", Pay).Methods("POST") }
"#,
    );
    assert_eq!(endpoint.uri, "/pay");
    assert_eq!(endpoint.http_method, models::HttpMethod::POST);
    assert_eq!(endpoint.router_variable.as_deref(), Some("r"));
    assert_eq!(endpoint.enclosing_function.as_deref(), Some("setup"));
}

#[test]
fn go_package_level_registration_has_no_router() {
    let endpoint = single_endpoint(
        r#"
package main

import "net/http"

func main() { http.HandleFunc("GET /health", h) }
"#,
    );
    assert_eq!(endpoint.uri, "/health");
    assert_eq!(endpoint.http_method, models::HttpMethod::GET);
    assert_eq!(endpoint.router_variable, None);
    assert_eq!(endpoint.enclosing_function.as_deref(), Some("main"));
}

#[test]
fn go_closure_registration_uses_outer_function() {
    let endpoint = single_endpoint(
        r#"
package main

func routes() { r := chi.NewRouter(); register := func() { r.Get("/x", h) }; register() }
"#,
    );
    assert_eq!(endpoint.uri, "/x");
    assert_eq!(endpoint.http_method, models::HttpMethod::GET);
    assert_eq!(endpoint.router_variable.as_deref(), Some("r"));
    assert_eq!(endpoint.enclosing_function.as_deref(), Some("routes"));
}

#[test]
fn go_gorilla_receiverless_registration_is_kept() {
    let endpoint = single_endpoint(
        r#"
package main

import "github.com/gorilla/mux"

func setup() { HandleFunc("/x", h).Methods("GET") }
"#,
    );
    assert_eq!(endpoint.uri, "/x");
    assert_eq!(endpoint.http_method, models::HttpMethod::GET);
    assert_eq!(endpoint.router_variable, None);
    assert_eq!(endpoint.enclosing_function.as_deref(), Some("setup"));
}

#[test]
fn go_top_level_registration_has_no_enclosing_function() {
    let endpoint = single_endpoint(
        r#"
package main

var r = chi.NewRouter()
var _ = r.Get("/top", h)
"#,
    );
    assert_eq!(endpoint.uri, "/top");
    assert_eq!(endpoint.http_method, models::HttpMethod::GET);
    assert_eq!(endpoint.router_variable.as_deref(), Some("r"));
    assert_eq!(endpoint.enclosing_function, None);
}

#[test]
fn gin_group_route_path_is_relative() {
    let endpoint = single_endpoint(
        r#"
package main

func startRest() {
    router := gin.Default()
    routerGroup := router.Group("/api")
    routerGroup.GET("/customers/:id", getCustomer)
}
"#,
    );
    assert_eq!(endpoint.uri, "/customers/:id");
    assert_eq!(endpoint.router_variable.as_deref(), Some("routerGroup"));
}

#[test]
fn chi_router_parameter_extracted() {
    let endpoint = single_endpoint(
        r#"
package main

import "github.com/go-chi/chi/v5"

func routes(r chi.Router) { r.Get("/status", status) }
"#,
    );
    assert_eq!(endpoint.uri, "/status");
    assert_eq!(endpoint.http_method, models::HttpMethod::GET);
    assert_eq!(endpoint.router_variable.as_deref(), Some("r"));
    assert_eq!(endpoint.enclosing_function.as_deref(), Some("routes"));
}

#[test]
fn serve_mux_parameter_on_method() {
    let endpoint = single_endpoint(
        r#"
package main

import "net/http"

func (s *Server) register(mux *http.ServeMux) { mux.HandleFunc("GET /items", s.list) }
"#,
    );
    assert_eq!(endpoint.uri, "/items");
    assert_eq!(endpoint.http_method, models::HttpMethod::GET);
    assert_eq!(endpoint.enclosing_function.as_deref(), Some("register"));
}

#[test]
fn unrelated_parameter_type_ignored() {
    let code = r#"
package main

type Cache struct{}

func f(c *Cache) { c.Get("/key", v) }
"#;
    let record = extract_syntactic(code, "x.go").expect("Go extraction should succeed");
    assert!(record.endpoints.is_empty(), "{:?}", record.endpoints);
}

#[test]
fn gin_context_parameter_ignored() {
    let code = r#"
package main

import "github.com/gin-gonic/gin"

func h(c *gin.Context) { c.Get("/key", v) }
"#;
    let record = extract_syntactic(code, "x.go").expect("Go extraction should succeed");
    assert!(record.endpoints.is_empty(), "{:?}", record.endpoints);
}

#[test]
fn closure_parameter_not_extracted() {
    let code = r#"
package main

import "github.com/go-chi/chi/v5"

func routes(r chi.Router) { s.Register(func(r chi.Router) { r.Get("/x", h) }) }
"#;
    let record = extract_syntactic(code, "x.go").expect("Go extraction should succeed");
    assert!(
        record.endpoints.iter().all(|e| e.uri != "/x"),
        "{:?}",
        record.endpoints
    );
}

#[test]
fn records_nested_composite_configuration_fields() {
    let code = r#"
package main

func main() {
    config := Config{
        Exchange: "orders",
        Queue: QueueConfig{Name: "orders-created"},
    }
    _ = config
}

"#;

    let record = extract_syntactic(code, "main.go").expect("Go extraction should succeed");
    let assignments = record
        .assignments
        .values()
        .map(|assignment| (&assignment.variable_name, &assignment.value))
        .collect::<Vec<_>>();
    assert!(
        assignments
            .iter()
            .any(|(name, value)| *name == "config.Exchange" && *value == "\"orders\""),
        "assignments: {assignments:?}"
    );
    assert!(
        assignments
            .iter()
            .any(|(name, value)| *name == "config.Queue.Name" && *value == "\"orders-created\""),
        "assignments: {assignments:?}"
    );
}

#[test]
fn extracts_fluent_rabbitmq_configuration_edges() {
    let code = r#"
package rabbitmq

import "example/internal/pkg/rabbitmq/configurations"

func configure(builder configurations.RabbitMQConfigurationBuilder) {
    builder.AddProducer(events.ProductCreatedV1{}, nil).
        AddConsumer(events.ProductCreatedV1{}, nil)
}
"#;

    let mut typed = models::ir::project::TypedFileRecord::from(
        extract_syntactic(code, "config/rabbitmq.go").expect("Go extraction should succeed"),
    );
    identify(&mut typed);
    assert_eq!(
        typed.raw_message_edges.len(),
        3,
        "{:?}",
        typed.call_statements
    );
    assert!(typed.raw_message_edges.iter().any(|edge| {
        edge.role == models::MessageRole::Producer
            && edge.destination == "product_created_v1:product_created_v1"
    }));
    assert!(typed.raw_message_edges.iter().any(|edge| {
        edge.role == models::MessageRole::Consumer && edge.destination == "product_created_v1"
    }));
}

#[test]
fn extracts_grpc_client_calls_and_server_registration() {
    let client_code = r#"
package gateway
import "google.golang.org/grpc"
func forward(conn *grpc.ClientConn) {
    client := pb.NewProductServiceClient(conn)
    client.GetProduct(ctx, &pb.GetProductRequest{})
}
"#;
    let server_code = r#"
package product
import "google.golang.org/grpc"
func serve(s *grpc.Server) {
    pb.RegisterProductServiceServer(s, &ProductServer{})
}
"#;

    let mut client = models::ir::project::TypedFileRecord::from(
        extract_syntactic(client_code, "gateway/client.go").expect("Go extraction should succeed"),
    );
    let mut server = models::ir::project::TypedFileRecord::from(
        extract_syntactic(server_code, "product/main.go").expect("Go extraction should succeed"),
    );
    identify(&mut client);
    identify(&mut server);

    assert!(
        client.raw_message_edges.iter().any(|edge| {
            edge.protocol == models::CommunicationProtocol::Grpc
                && edge.role == models::MessageRole::Producer
                && edge.destination == "ProductService/GetProduct"
        }),
        "{:?}",
        client.call_statements
    );
    assert!(server.raw_message_edges.iter().any(|edge| {
        edge.protocol == models::CommunicationProtocol::Grpc
            && edge.role == models::MessageRole::Consumer
            && edge.destination == "ProductService"
    }));
}

#[test]
fn extracts_grpc_client_from_multi_assignment() {
    let code = r#"
package broker
import "google.golang.org/grpc"
func forward() {
    conn, err := grpc.Dial("logger-service:50001")
    _ = err
    c, err := logs.NewLogServiceClient(conn)
    c.WriteLog(ctx, &logs.LogRequest{})
}
"#;
    let mut typed = models::ir::project::TypedFileRecord::from(
        extract_syntactic(code, "broker/handlers.go").expect("Go extraction should succeed"),
    );
    identify(&mut typed);
    assert!(
        typed.raw_message_edges.iter().any(|edge| {
            edge.protocol == models::CommunicationProtocol::Grpc
                && edge.role == models::MessageRole::Producer
                && edge.destination == "LogService/WriteLog"
        }),
        "assignments: {:?}; calls: {:?}",
        typed.assignments,
        typed.call_statements
    );
}

#[test]
fn self_referential_scope_binding_terminates() {
    let scope = std::collections::HashMap::from([(
        "cfg.api".to_string(),
        "join(cfg.api, cfg.api)".to_string(),
    )]);
    let value = super::shared::evaluate_expression_text("cfg.api", &scope);
    assert!(value.starts_with("join("), "{value}");
}

#[test]
fn major_version_import_paths_use_package_name_as_alias() {
    let code = r#"
package api

import (
    "github.com/go-chi/chi/v5"
    "github.com/labstack/echo/v4"
    "k8s.io/api/core/v1"
    web "github.com/gofiber/fiber/v2"
)

func listItems() {}

func routes() {
    router := chi.NewMux()
    router.Get("/items", listItems)
}
"#;

    let record = extract_syntactic(code, "api/routes.go").expect("Go extraction should succeed");
    let aliases = record
        .imports
        .iter()
        .map(|import| import.module_alias.as_str())
        .collect::<Vec<_>>();
    assert_eq!(aliases, ["chi", "echo", "v1", "web"]);
    assert_eq!(record.endpoints.len(), 1);
    assert_eq!(record.endpoints[0].uri, "/items");
}

fn resolved_rest_uris(code: &str) -> Vec<String> {
    let record = extract_syntactic(code, "client.go").expect("Go extraction should succeed");
    let mut typed = models::ir::project::TypedFileRecord::from(record);
    identify(&mut typed);
    typed
        .raw_restcalls
        .iter()
        .map(|call| call.target_uri.clone())
        .collect()
}

#[test]
fn terminates_on_self_recursive_url_helper() {
    let code = r#"
package main

import "net/http"

func buildURL(path string) string {
    return buildURL(path)
}

func call() {
    url := buildURL("/users")
    _, _ = http.Get(url)
}
"#;

    let uris = resolved_rest_uris(code);
    assert_eq!(uris.len(), 1, "resolved URIs: {uris:?}");
}

#[test]
fn terminates_on_mutually_recursive_url_helpers() {
    let code = r#"
package main

import "net/http"

func ping(path string) string {
    return pong(path)
}

func pong(path string) string {
    return ping(path)
}

func call() {
    url := ping("/users")
    _, _ = http.Get(url)
}
"#;

    let uris = resolved_rest_uris(code);
    assert_eq!(uris.len(), 1, "resolved URIs: {uris:?}");
}

#[test]
fn terminates_on_selector_bound_to_its_own_suffix() {
    // mongo-driver's find_and_modify.go: `famr.Value` is bound to text that
    // contains `element.Value`, which the `.Value` suffix lookup maps back
    // onto the same binding (issue #138).
    let code = r#"
package main

func parse(element Element) {
    famr.Value, ok = element.Value().DocumentOK()
    valDoc, ok := element.Value().DocumentOK()
    use(valDoc)
}
"#;

    let record =
        extract_syntactic(code, "find_and_modify.go").expect("Go extraction should succeed");
    assert!(
        record
            .call_statements
            .iter()
            .any(|call| call.metadata.function_name == "use"),
        "calls: {:?}",
        record.call_statements
    );
}

#[test]
fn comments_are_not_operands() {
    let code = r#"
package main

import (
    "fmt"
    "net/http"
)

type Config struct{ Base string }

func base() string { return /* host */ "http://b:80" }

func call() {
    url := /* full */ "http://b:80/assigned"
    cfg := Config{Base: /* host */ "http://b:80"}
    _, _ = http.Get(url)
    _, _ = http.Get("http://b:80" + /* v1 */ "/concat")
    _, _ = http.Get((/* a */ "http://b:80/paren"))
    _, _ = http.Get(fmt.Sprintf(/* f */ "http://%s:80/format", /* host */ "b"))
    _, _ = http.Get(base() + "/helper")
    _, _ = http.Get(cfg.Base + "/field")
}
"#;
    let expected = ["assigned", "concat", "paren", "format", "helper", "field"]
        .map(|path| format!("http://b:80/{path}"));
    assert_eq!(resolved_rest_uris(code), expected);
}

#[test]
fn comment_before_a_route_keeps_the_route() {
    let code = r#"
package main

import "net/http"

func list(w http.ResponseWriter, r *http.Request) {}

func main() { http.HandleFunc(/* path */ "GET /items", list) }
"#;
    let record = extract_syntactic(code, "main.go").expect("Go extraction should succeed");
    let uris: Vec<_> = record.endpoints.iter().map(|e| e.uri.as_str()).collect();
    assert_eq!(uris, ["/items"]);
}

#[test]
fn comment_inside_a_struct_argument_is_dropped() {
    let code = r#"
package main

func send(w *kafka.Writer) {
    w.WriteMessages(ctx, kafka.Message{Topic: /* was "old" */ "orders"})
}
"#;
    let record = extract_syntactic(code, "main.go").expect("Go extraction should succeed");
    let call = record
        .call_statements
        .iter()
        .find(|call| call.metadata.function_name == "w.WriteMessages")
        .expect("the send call");
    for text in [&call.metadata.arguments[1].value, &call.raw_arguments[1]] {
        assert!(!text.contains("old"), "{text}");
    }
}

#[test]
fn plus_in_a_comment_is_not_a_concatenation() {
    let code = "package main\n\nfunc f() { use(limit * /* +1 */ 2) }\n";
    let record = extract_syntactic(code, "main.go").expect("Go extraction should succeed");
    assert_eq!(
        record.call_statements[0].metadata.arguments[0].value,
        "limit * 2"
    );
}

/// The source from the place of a call on.
fn from_offset<'a>(code: &'a str, function: &str, offset: Option<u32>) -> &'a str {
    let start = code.find(function).expect("function in source");
    &code[start + offset.expect("place of the call") as usize..]
}

#[test]
fn rest_and_grpc_calls_keep_their_place() {
    let code = r#"package main

import (
    "net/http"
    pb "shop/pb"
)

func refresh(client pb.StockClient) {
    http.Get("http://cart/a")
    http.Get("http://cart/b")
    client.Reserve(ctx, item)
}
"#;
    let main = "package main\nfunc main() { refresh(pb.NewStockClient(conn)) }\n";
    let parsed = |(code, path)| {
        extract_syntactic(code, path)
            .expect("Go source parses")
            .into()
    };
    let mut files: Vec<models::ir::project::TypedFileRecord> =
        [(code, "cart/stock.go"), (main, "cart/main.go")]
            .map(parsed)
            .into();
    files.iter_mut().for_each(identify);
    resolve_project_message_edges(&mut files);

    let calls = files[0].raw_restcalls.iter();
    let calls: Vec<_> = calls
        .map(|call| from_offset(code, "func refresh", call.offset))
        .collect();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].starts_with(r#"http.Get("http://cart/a")"#));
    assert!(calls[1].starts_with(r#"http.Get("http://cart/b")"#));

    let [edge] = &files[0].raw_message_edges[..] else {
        panic!("{:?}", files[0].raw_message_edges);
    };
    assert_eq!(edge.destination, "Stock/Reserve");
    assert!(from_offset(code, "func refresh", edge.offset).starts_with("client.Reserve("));
    // Not `cart/main.go`, which only calls `refresh`.
    assert_eq!(edge.file_path, "cart/stock.go");
}

#[test]
fn caller_in_another_package_sends_the_message() {
    let code = "package bus\nimport amqp \"github.com/rabbitmq/amqp091-go\"\n\
                func Send(ch *amqp.Channel, key string) { ch.Publish(\"shop\", key, false, false, m) }\n";
    let near = "package bus\nfunc Paid() { Send(ch, \"paid\") }\n";
    let far = "package main\nimport \"x/bus\"\nfunc main() { bus.Send(ch, \"sent\") }\n";
    let parsed = |(code, path)| {
        extract_syntactic(code, path)
            .expect("Go source parses")
            .into()
    };
    let sources = [
        (code, "x/bus/send.go"),
        (near, "x/bus/paid.go"),
        (far, "x/cart/main.go"),
    ];
    let mut files: Vec<models::ir::project::TypedFileRecord> = sources.map(parsed).into();
    files.iter_mut().for_each(identify);
    resolve_project_message_edges(&mut files);
    let edges = files[0].raw_message_edges.iter();
    let mut sent: Vec<_> = edges
        .map(|e| {
            (
                e.routing_key.as_deref().unwrap_or_default(),
                e.file_path.as_str(),
            )
        })
        .collect();
    sent.sort();
    assert_eq!(
        sent,
        [
            ("\"paid\"", "x/bus/send.go"),
            ("\"sent\"", "x/cart/main.go")
        ]
    );
}
