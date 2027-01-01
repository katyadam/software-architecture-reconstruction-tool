mod decorator;
mod express;
mod fastify;

use models::Endpoint;
use tree_sitter::Tree;

use crate::extraction::endpoints::{
    decorator::DecoratorEndpointExtractor, express::ExpressEndpointExtractor,
    fastify::FastifyEndpointExtractor,
};

pub struct EndpointsExtractor;

impl EndpointsExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<Endpoint> {
        let is_ts = file_name.ends_with(".ts") || file_name.ends_with(".tsx");
        let mut endpoints = Vec::new();
        endpoints.extend(ExpressEndpointExtractor.extract(code, tree, file_name));
        if is_ts {
            endpoints.extend(DecoratorEndpointExtractor.extract(code, tree, file_name));
        }
        endpoints.extend(FastifyEndpointExtractor.extract(code, tree, file_name));
        endpoints
    }
}

/// Normalize Express `:param` segments to `{param}` and clean up double slashes.
pub fn normalize_js_route(route: &str) -> String {
    if route.is_empty() {
        return "/".to_string();
    }
    let normalized: String = route
        .split('/')
        .map(|seg| {
            if seg.starts_with(':') {
                format!("{{{}}}", &seg[1..])
            } else {
                seg.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("/");
    if normalized.starts_with('/') {
        normalized
    } else {
        format!("/{}", normalized)
    }
}

/// Join a class-level prefix with a method-level path segment.
pub fn join_prefix(prefix: &str, path: &str) -> String {
    let prefix = prefix.trim_end_matches('/');
    let path = path.trim_start_matches('/');
    let joined = if path.is_empty() {
        prefix.to_string()
    } else if prefix.is_empty() {
        format!("/{}", path)
    } else {
        format!("{}/{}", prefix, path)
    };
    normalize_js_route(&joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::HttpMethod;
    use tree_sitter::Parser;

    fn parse(code: &str, file_name: &str) -> tree_sitter::Tree {
        let mut parser = Parser::new();
        if file_name.ends_with(".ts") || file_name.ends_with(".tsx") {
            parser
                .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
                .unwrap();
        } else {
            parser
                .set_language(&tree_sitter_javascript::LANGUAGE.into())
                .unwrap();
        }
        parser.parse(code, None).unwrap()
    }

    fn extract(code: &str, file_name: &str) -> Vec<Endpoint> {
        let tree = parse(code, file_name);
        EndpointsExtractor.extract(code, &tree, file_name)
    }

    // ── normalize helpers ──────────────────────────────────────────────────

    #[test]
    fn normalize_param_segments() {
        assert_eq!(normalize_js_route("/:id"), "/{id}");
        assert_eq!(
            normalize_js_route("/users/:id/posts/:pid"),
            "/users/{id}/posts/{pid}"
        );
        assert_eq!(normalize_js_route("/"), "/");
        assert_eq!(normalize_js_route(""), "/");
    }

    #[test]
    fn join_prefix_cases() {
        assert_eq!(
            join_prefix("/api/v1/booking", "create"),
            "/api/v1/booking/create"
        );
        assert_eq!(join_prefix("", ""), "/");
        assert_eq!(join_prefix("health", ""), "/health");
        assert_eq!(join_prefix("", "users"), "/users");
        assert_eq!(
            join_prefix("/api/v1/booking/", "/create"),
            "/api/v1/booking/create"
        );
    }

    // ── Express / Koa-router ───────────────────────────────────────────────

    #[test]
    fn express_simple_routes() {
        let code = r#"
const router = new KoaRouter();
router.get('/', articleController.find);
router.post('/', jwt, articleController.add);
router.get('/:id', articleController.findById);
router.put('/:id', jwt, articleController.update);
router.delete('/:id', jwt, articleController.delete);
"#;
        let eps = extract(code, "test.js");
        let uris: Vec<_> = eps
            .iter()
            .map(|e| (e.http_method, e.uri.as_str()))
            .collect();
        assert!(uris.contains(&(HttpMethod::GET, "/")));
        assert!(uris.contains(&(HttpMethod::POST, "/")));
        assert!(uris.contains(&(HttpMethod::GET, "/{id}")));
        assert!(uris.contains(&(HttpMethod::PUT, "/{id}")));
        assert!(uris.contains(&(HttpMethod::DELETE, "/{id}")));
    }

    #[test]
    fn express_app_post() {
        let code = r#"
app.post('/api/v1/booking/create', authenticateMiddleware([{"jwt":[]}]), async function handler(req, res) {});
"#;
        let eps = extract(code, "test.js");
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].http_method, HttpMethod::POST);
        assert_eq!(eps[0].uri, "/api/v1/booking/create");
    }

    // ── NestJS decorators ──────────────────────────────────────────────────

    #[test]
    fn nestjs_no_prefix_no_path() {
        let code = r#"
import { Controller, Get, Post } from '@nestjs/common';

@Controller()
export class AppController {
    @Get()
    getHello(): string { return ''; }

    @Post()
    createOrder() {}
}
"#;
        let eps = extract(code, "test.ts");
        let uris: Vec<_> = eps
            .iter()
            .map(|e| (e.http_method, e.uri.as_str()))
            .collect();
        assert!(
            uris.contains(&(HttpMethod::GET, "/")),
            "GET / not found, got: {:?}",
            uris
        );
        assert!(
            uris.contains(&(HttpMethod::POST, "/")),
            "POST / not found, got: {:?}",
            uris
        );
    }

    #[test]
    fn nestjs_with_controller_prefix() {
        let code = r#"
@Controller('health')
export class HealthController {
    @Get()
    check() {}
}
"#;
        let eps = extract(code, "test.ts");
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].http_method, HttpMethod::GET);
        assert_eq!(eps[0].uri, "/health");
    }

    #[test]
    fn nestjs_with_method_path() {
        let code = r#"
@Controller('users')
export class UserController {
    @Get('get')
    get() {}
    @Delete(':id')
    delete() {}
}
"#;
        let eps = extract(code, "test.ts");
        let uris: Vec<_> = eps
            .iter()
            .map(|e| (e.http_method, e.uri.as_str()))
            .collect();
        assert!(
            uris.contains(&(HttpMethod::GET, "/users/get")),
            "got: {:?}",
            uris
        );
        assert!(
            uris.contains(&(HttpMethod::DELETE, "/users/{id}")),
            "got: {:?}",
            uris
        );
    }

    // ── tsoa decorators ────────────────────────────────────────────────────

    #[test]
    fn tsoa_route_post() {
        let code = r#"
import { Body, Controller, Post, Route } from 'tsoa';

@Route('/api/v1/booking')
export class CreateBookingController extends Controller {
    @Post('create')
    public async createBooking() {}
}
"#;
        let eps = extract(code, "test.ts");
        assert_eq!(
            eps.len(),
            1,
            "expected 1 endpoint, got: {:?}",
            eps.iter().map(|e| &e.uri).collect::<Vec<_>>()
        );
        assert_eq!(eps[0].http_method, HttpMethod::POST);
        assert_eq!(eps[0].uri, "/api/v1/booking/create");
    }

    // ── Fastify route objects ──────────────────────────────────────────────

    #[test]
    fn fastify_route_object() {
        let code = r#"
export default {
  method: 'POST',
  path: '/',
  handler: async ({ body }) => {
    return { id: 1 }
  },
}
"#;
        let eps = extract(code, "test.js");
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].http_method, HttpMethod::POST);
        assert_eq!(eps[0].uri, "/");
    }

    #[test]
    fn fastify_route_get() {
        let code = r#"
export default {
  method: 'GET',
  path: '/subscriptions/:id',
  handler: async (req, reply) => { return {}; },
}
"#;
        let eps = extract(code, "test.js");
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].http_method, HttpMethod::GET);
        assert_eq!(eps[0].uri, "/subscriptions/{id}");
    }
}
