pub mod client_types;
pub mod feign;
pub(crate) mod feign_calls;
pub mod rest_template;
pub mod spring;
pub mod strategy;
mod web_client;
const HTTP_METHODS: &[&str] = &["get", "post", "delete", "put", "patch"];
