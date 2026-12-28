mod chi;
mod closures;
mod gorilla;
mod receivers;
mod serve_mux;
mod shared;
mod web;

use std::collections::HashMap;

use models::{Assignment, AssignmentKey, HttpMethod, Import};
use tree_sitter::Node;

pub(super) use self::closures::{
    ClosureRouter, closure_routers, receiver_and_method, receiver_router, scoped_router,
};
pub(super) use self::shared::{
    ROUTER_CONSTRUCTORS, ROUTER_PARAMETER_TYPES, SERVE_MUX_PARAMETER_TYPES, is_router_type,
};
use self::{
    chi::ChiStrategy,
    gorilla::GorillaStrategy,
    serve_mux::{ServeMuxHandleFuncStrategy, ServeMuxHandleStrategy},
    web::WebStrategy,
};

pub(super) struct EndpointMatch {
    pub method: HttpMethod,
    pub path: String,
    pub handler: String,
    pub router: Option<String>,
}

pub(super) struct ExtractParams<'a> {
    pub node: Node<'a>,
    pub code: &'a str,
    pub globals: &'a HashMap<String, String>,
    pub assignments: &'a HashMap<AssignmentKey, Assignment>,
    pub imports: &'a [Import],
    pub closures: &'a [ClosureRouter<'a>],
}

pub(super) trait EndpointIdentificationStrategy: Sync {
    fn identify(&self, params: &ExtractParams<'_>) -> Option<EndpointMatch>;
}

static GORILLA: GorillaStrategy = GorillaStrategy;
static CHI: ChiStrategy = ChiStrategy;
static SERVE_MUX_HANDLE: ServeMuxHandleStrategy = ServeMuxHandleStrategy;
static SERVE_MUX_HANDLE_FUNC: ServeMuxHandleFuncStrategy = ServeMuxHandleFuncStrategy;
static WEB: WebStrategy = WebStrategy;
static STRATEGIES: &[&dyn EndpointIdentificationStrategy] = &[
    &GORILLA,
    &CHI,
    &SERVE_MUX_HANDLE,
    &SERVE_MUX_HANDLE_FUNC,
    &WEB,
];

pub(super) fn strategies() -> &'static [&'static dyn EndpointIdentificationStrategy] {
    STRATEGIES
}
