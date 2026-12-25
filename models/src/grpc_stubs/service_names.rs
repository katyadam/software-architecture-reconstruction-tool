//! When two gRPC service names mean the same service. A name has its proto package only
//! where the project shows it, so a missing one proves nothing.

/// Whole names when both have a package, else the last segment, with an optional
/// `Service`: a client in a field `rateClient` is named `RateService`, while
/// `RegisterRateServer` names `Rate`.
pub fn same_service(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a.contains('.') && b.contains('.') {
        return a == b;
    }
    without_suffix(simple_name(a)) == without_suffix(simple_name(b))
}

/// `Rate` of `RateService`.
pub fn without_suffix(name: &str) -> &str {
    name.strip_suffix("Service")
        .filter(|n| !n.is_empty())
        .unwrap_or(name)
}

/// `Orders` of `shop.v1.Orders`.
pub fn simple_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The service of a destination `<Service>` or `<Service>/<Method>`.
pub fn service_of(destination: &str) -> &str {
    destination.split('/').next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_count_only_if_both_are_known() {
        assert!(same_service("a.Orders", "a.Orders"));
        assert!(!same_service("a.Orders", "b.Orders"));
        assert!(same_service("a.Orders", "Orders"));
        assert!(same_service("RateService", "a.Rate"));
        assert!(!same_service("", ""));
        assert!(!same_service("Service", "S"));
    }
}
