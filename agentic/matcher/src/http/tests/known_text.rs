//! Known text beside a hole is evidence for an endpoint, or against it.

use super::*;

#[test]
fn literal_without_the_known_text_is_no_match() {
    for (target, uri) in [
        ("{url}/v1/order-items-{a}", "/v1/order"),
        ("http://beta:8080/v1/order-items-{a}", "/v1/order"),
        ("{url}/v1/files/{a}.json", "/v1/files/list"),
        ("{url}/v1/files/{a}.json", "/v1/files/{x}.xml"),
        ("{url}/shop/order-items-{a}/lines", "/shop/order/lines"),
        ("/order-items-{a}/lines", "/order/lines"),
        ("/order-items-{a}/lines", "/v3/order/lines"),
        ("{url}/order-items-{a}/lines", "/{tenant}/order/lines"),
        ("{url}/shop{path}.json", "/shop/list"),
    ] {
        assert!(!reached_by_path(target, uri), "{target} {uri}");
    }
}

#[test]
fn segment_that_can_be_equal_is_a_match() {
    for (target, uri) in [
        ("{url}/v1/orders/order-{a}", "/v1/orders/order-all"),
        ("{url}/v1/orders/order-{a}", "/v1/orders/:id"),
        ("{url}/v1/order{query}&page={n}", "/v1/order"),
        ("{base}-api/orders/{a}", "/orders/{x}"),
        ("/order-items-{a}/lines", "/order-items-{x}/lines"),
        ("/{service}/lines", "/order/lines"),
        // Lost router prefix, and more path in the hole.
        ("/order-items-{a}/lines", "/v3/order-items-{x}/lines"),
        ("/order-items-{a}/lines", "/lines"),
        ("/users{path}/lines", "/users/all/lines"),
        ("/users{path}/lines", "/v3/users/all/lines"),
        ("{url}/shop{path}/lines", "/shop/orders/lines"),
        ("{url}/shop{path}/lines", "/shop/orders/all/lines"),
        ("http://beta:8080/shop{path}/lines", "/orders/lines"),
        ("/api{version}/orders", "/v2/orders"),
        ("{url}/user-{id}{path}/lines", "/user-{x}/orders/lines"),
    ] {
        assert!(reached_by_path(target, uri), "{target} {uri}");
    }
}

#[test]
fn word_beside_a_hole_is_evidence() {
    for (target, uri) in [
        ("{url}/users{query}", "/users"),
        ("http://beta:8080/users{query}", "/users"),
        ("http://alias:8080/users{query}", "/users"),
        ("{url}/user-{a}", "/user-{x}"),
        ("/users{query}", "/users"),
    ] {
        assert!(reached_by_path(target, uri), "{target} {uri}");
    }
}

#[test]
fn weak_text_beside_a_hole_is_no_evidence() {
    for (target, uri) in [
        ("{url}/user-{a}", "/order-{x}"),
        ("{url}/user{query}", "/users"),
        ("{url}/{a}.json", "/{x}.json"),
        ("{url}/v{n}/{a}", "/v{n}/{x}"),
        ("{url}/v1{query}", "/v1"),
        ("{url}/v1.{n}/{a}", "/v1.{n}/{x}"),
        ("{url}/:id", "/:id"),
        ("{url}/${a.path}/{b}", "/${c.path}/{x}"),
        // The first segment can be the base url.
        ("/users{query}", "/admin/users"),
    ] {
        assert!(!reached_by_path(target, uri), "{target} {uri}");
    }
}
