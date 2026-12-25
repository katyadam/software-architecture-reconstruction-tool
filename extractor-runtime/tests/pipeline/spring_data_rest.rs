//! Endpoints of Spring Data REST repositories (#214).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir,
    context_paths::apply_context_paths,
    dispatch_syntactic, evaluate,
    pass3::{pass_attr, pass_module},
    placeholders::{bind_configuration, scopes_in_memory},
};

const REPOSITORY: &str = "a/src/main/java/x/CustomerRepository.java";
const CONFIG: &str = "a/src/main/java/x/Config.java";
const PROPERTIES: &str = "a/src/main/resources/application.properties";
const PLAIN: &str = "public interface R extends CrudRepository<Customer, Long> {}";
const CRUD: &[&str] = &[
    "DELETE /{id}",
    "GET ",
    "GET /{id}",
    "PATCH /{id}",
    "POST ",
    "PUT /{id}",
];

fn imports(declaration: &str) -> String {
    format!(
        "package x;\nimport org.springframework.data.repository.*;\nimport org.springframework.data.rest.core.annotation.*;\n{declaration}"
    )
}

/// `METHOD uri` of each endpoint of a module with `files`, sorted.
fn endpoints(files: &[(&str, &str)]) -> Vec<String> {
    let pom = ("a/pom.xml", "<project><artifactId>a</artifactId></project>");
    let files: Vec<_> = [pom]
        .iter()
        .chain(files)
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    let scopes = scopes_in_memory(&files);
    let mut records: Vec<_> = files
        .iter()
        .filter_map(|(path, text)| dispatch_syntactic(text, path).unwrap())
        .collect();
    bind_configuration(&mut records, &scopes);
    let ir = build_project_ir(records);
    let none = HashMap::new();
    let attrs = pass_attr::resolve_all(&ir, &none);
    let consts = pass_module::resolve_all(&ir, &none, &attrs);
    let mut ir = evaluate(&ir, &none, &attrs, &consts);
    apply_context_paths(&mut ir, &scopes);
    assert!(ir.endpoints.iter().all(|e| e.router_variable.is_none()));
    let shown = |e: &models::Endpoint| format!("{:?} {}", e.http_method, e.uri);
    let mut found: Vec<String> = ir.endpoints.iter().map(shown).collect();
    found.sort();
    found
}

fn of(declaration: &str) -> Vec<String> {
    endpoints(&[(REPOSITORY, &imports(declaration))])
}

/// All operations of the collection at `path`.
fn crud(path: &str) -> Vec<String> {
    let at = |operation: &&str| operation.replacen(' ', &format!(" {path}"), 1);
    CRUD.iter().map(at).collect()
}

fn annotated(attributes: &str, supertypes: &str, body: &str) -> Vec<String> {
    of(&format!(
        "@RepositoryRestResource{attributes} interface R extends {supertypes} {{ {body} }}"
    ))
}

const JPA: &str = "JpaRepository<Customer, Long>";

#[test]
fn annotated_repository_serves_collection_and_items() {
    let paging = "PagingAndSortingRepository<Customer, Long>";
    let named = r#"(collectionResourceRel = "c", path = "customer")"#;
    assert_eq!(annotated(named, paging, ""), crud("/customer"));
    assert_eq!(annotated("", JPA, ""), crud("/customers"));
    assert_eq!(annotated(r#"(path = "")"#, JPA, ""), crud("/customers"));
    let old =
        "@RestResource(path = \"people\") interface R extends CrudRepository<x.Person, Long> {}";
    assert_eq!(of(old), crud("/people"));
}

#[test]
fn query_methods_are_searches() {
    let body = r#"List<Customer> findByName(@Param("name") String name);
        @RestResource(path = "mail") Customer findByEmail(String email);
        @RestResource(exported = false) Customer findBySecret(String secret);
        @Query("q") Date lastUpdate();
        Optional<Customer> findById(Long id);
        default int size() { return 0; }"#;
    let mut expected = crud("/c");
    for search in ["findByName", "lastUpdate", "mail"] {
        expected.push(format!("GET /c/search/{search}"));
    }
    expected.sort();
    assert_eq!(annotated(r#"(path = "c")"#, JPA, body), expected);
}

#[test]
fn only_offered_operations_are_served() {
    let read_only = "Page<Customer> findAll(org.springframework.data.domain.Pageable p); Optional<Customer> findById(Long id);";
    let marker = "Repository<Customer, Long>";
    let got = annotated("", marker, read_only);
    assert_eq!(got, ["GET /customers", "GET /customers/{id}"]);
    let no_reads = "void delete(Customer c); List<Customer> findAll(Specification s); Customer findOne(Specification<Customer> s);";
    assert!(annotated("", marker, no_reads).is_empty());
    let paging = "ListPagingAndSortingRepository<Customer, Long>";
    assert_eq!(annotated("", paging, ""), ["GET /customers"]);
    let hidden =
        "@Override @RestResource(exported = false) void deleteById(@Param(value = \"id\") Long id);
        @RestResource(exported = false) default <S extends Customer> S save(S s) { return s; }";
    let got = annotated("", JPA, hidden);
    assert_eq!(got, ["GET /customers", "GET /customers/{id}"]);
}

#[test]
fn hidden_repositories_are_not_served() {
    assert!(annotated("(exported = false)", JPA, "Customer findByName(String n);").is_empty());
    assert!(of(&format!("@NoRepositoryBean {PLAIN}")).is_empty());
    let test = "a/src/test/java/x/R.java";
    let code =
        imports("@RepositoryRestResource interface R extends CrudRepository<Customer, Long> {}");
    assert!(endpoints(&[(test, &code)]).is_empty());
    // A path that is not known.
    assert!(annotated("(path = Paths.C)", JPA, "").is_empty());
}

#[test]
fn public_repository_needs_data_rest_in_its_module() {
    let plain = "package x;\nimport org.springframework.data.repository.CrudRepository;\n";
    let repository = (REPOSITORY, &*format!("{plain}{PLAIN}"));
    let hidden = (
        REPOSITORY,
        &*format!("{plain}{}", PLAIN.replace("public ", "")),
    );
    let other = imports(
        "@RepositoryRestResource(exported = false) interface O extends Repository<Item, Long> {}",
    );
    let beside = (CONFIG, other.as_str());
    assert!(endpoints(&[repository]).is_empty());
    assert_eq!(endpoints(&[repository, beside]), crud("/customers"));
    assert!(endpoints(&[hidden, beside]).is_empty());
    assert!(endpoints(&[repository, ("b/src/main/java/x/O.java", &other)]).is_empty());
    assert!(endpoints(&[repository, ("a/src/test/java/x/O.java", &other)]).is_empty());
    let strategy = (
        PROPERTIES,
        "spring.data.rest.detection-strategy=${S:annotated}",
    );
    assert!(endpoints(&[repository, beside, strategy]).is_empty());
    let import = |name: &str| {
        format!("package x;\nimport org.springframework.data.rest.core.{name};\nclass C {{}}")
    };
    let described = import("annotation.Description");
    assert!(endpoints(&[repository, (CONFIG, &described)]).is_empty());
    let handler = import("annotation.HandleBeforeCreate");
    assert_eq!(
        endpoints(&[repository, (CONFIG, &handler)]),
        crud("/customers")
    );
    // A package `test` in main code is no test.
    let (file, config) = (
        "/test/a/src/main/java/x/test/R.java",
        "/test/a/src/main/java/C.java",
    );
    let inside = [(file, repository.1), (config, handler.as_str())];
    assert_eq!(endpoints(&inside), crud("/customers"));
    // The project itself can be the only module.
    let (file, config) = ("src/main/java/x/r/R.java", "src/main/java/x/c/C.java");
    let flat = [(file, repository.1), (config, handler.as_str())];
    assert_eq!(endpoints(&flat), crud("/customers"));
}

fn configured(call: &str, properties: &str) -> Vec<String> {
    let code = imports(&format!("@RepositoryRestResource {PLAIN}"));
    let config = format!(
        "package x;\nimport org.springframework.data.rest.webmvc.config.*;\nclass C implements RepositoryRestConfigurer {{ void configureRepositoryRestConfiguration(RepositoryRestConfiguration config) {{ {call} }} }}"
    );
    endpoints(&[
        (REPOSITORY, &code),
        (CONFIG, &config),
        (PROPERTIES, properties),
    ])
}

#[test]
fn base_path_stands_between_context_path_and_repository() {
    let context = "server.servlet.context-path=/shop\n";
    let own = format!("{context}spring.data.rest.base-path=api/\n");
    assert_eq!(configured("", context), crud("/shop/customers"));
    assert_eq!(configured("", &own), crud("/shop/api/customers"));
    assert_eq!(
        configured("", "spring.data.rest.baseUri=/api"),
        crud("/api/customers")
    );
    // Code runs last.
    let call = r#"config.exposeIdsFor(Customer.class).setBasePath("/rest");"#;
    assert_eq!(configured(call, &own), crud("/shop/rest/customers"));
    let call = r#"config.setBaseUri(URI.create("/rest"));"#;
    assert_eq!(configured(call, ""), crud("/rest/customers"));
}

#[test]
fn unknown_base_path_and_hidden_methods_give_no_endpoints() {
    assert!(configured("config.setBasePath(base);", "").is_empty());
    assert!(configured("", "spring.data.rest.base-path=${BASE}").is_empty());
    assert!(configured("", "spring.data.rest.baseUri=http://h/api").is_empty());
    assert!(configured("config.disableDefaultExposure();", "").is_empty());
}
