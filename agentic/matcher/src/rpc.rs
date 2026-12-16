//! RPC adapter: client stub call -> receivers serving the same proto service.
//! Reads only `Address::Rpc`, so it holds for any language whose extractor
//! emits client (`New<S>Client`, `<S>Grpc.newBlockingStub`, `<S>Stub`) and
//! server (`Register<S>Server`) edges. The dial target is not used.

use agentic_models::{Address, ConnectionPoint, Fact, FactId, InteractionKind};
use agentic_tools::address_key;
use models::interaction_kind::{InteractionSignals, classify};

use crate::services::Services;

/// The rule name in a static fact.
const RULE: &str = "service";

/// Receivers in other configured services serving `call`'s proto service,
/// sorted by (service, point id). Unassigned (`""`) receivers never match.
pub fn candidates<'a>(
    call: &ConnectionPoint,
    receivers: &[&'a ConnectionPoint],
) -> Vec<&'a ConnectionPoint> {
    let Address::Rpc { service, .. } = &call.address else {
        return vec![];
    };
    let mut found: Vec<&ConnectionPoint> = receivers
        .iter()
        .copied()
        .filter(|r| !r.service.0.is_empty() && r.service != call.service)
        .filter(
            |r| matches!(&r.address, Address::Rpc { service: s, .. } if same_service(service, s)),
        )
        .collect();
    found.sort_by(|a, b| (&a.service, &a.id).cmp(&(&b.service, &b.id)));
    found
}

/// Whole names when both are package-qualified, else their last segment.
fn same_service(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a.contains('.') && b.contains('.') {
        return a == b;
    }
    canonical(last_segment(a)) == canonical(last_segment(b))
}

/// `Rate` of `RateService`: generated Go clients stored in a `rateClient`
/// field name the service `RateService`, while `RegisterRateServer` names `Rate`.
fn canonical(name: &str) -> &str {
    name.strip_suffix("Service")
        .filter(|n| !n.is_empty())
        .unwrap_or(name)
}

fn last_segment(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// `<Service>/<Method>` of `call`, the target named in facts.
pub fn target(call: &ConnectionPoint) -> String {
    address_key(&call.address)
}

/// The fact behind a static RPC link: `<service> | <address> <- <target>`.
pub fn static_fact(receiver: &ConnectionPoint, target: &str) -> Fact {
    Fact {
        id: FactId("f1".into()),
        tool: "static".into(),
        args: RULE.into(),
        text: format!(
            "{} | {} <- {target}",
            receiver.service.0,
            address_key(&receiver.address)
        ),
    }
}

/// Shared classification on the RPC path `/<Service>/<Method>`.
pub fn request_kind(call: &ConnectionPoint, services: &Services) -> InteractionKind {
    let path = format!("/{}", target(call));
    classify(
        &InteractionSignals {
            caller_file: call.element.file(),
            target_path: &path,
            target_uri: "",
        },
        services.urls(&call.service),
        services.all_urls(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::points::message;
    use crate::points::tests::edge;
    use agentic_models::{ServiceId, Side};
    use models::substitute::Substituter;
    use models::{CommunicationProtocol, MessageRole};

    fn point(role: MessageRole, service: &str, dest: &str) -> ConnectionPoint {
        let none = Substituter::new(&[]).expect("no constants");
        let side = match role {
            MessageRole::Producer => Side::Initiator,
            _ => Side::Receiver,
        };
        let mut e = edge(CommunicationProtocol::Grpc, role, dest);
        e.file_path = format!("{service}/main.go");
        message(e, side, ServiceId(service.into()), &none)
    }

    fn found(call: &str, receivers: &[(&str, &str)]) -> Vec<String> {
        let c = point(MessageRole::Producer, "gw", call);
        let rs: Vec<_> = receivers
            .iter()
            .map(|(s, d)| point(MessageRole::Consumer, s, d))
            .collect();
        let refs: Vec<_> = rs.iter().collect();
        candidates(&c, &refs)
            .iter()
            .map(|r| r.service.0.clone())
            .collect()
    }

    #[test]
    fn stub_links_to_registering_service() {
        let rs = [("auth", "UserService"), ("product", "ProductService")];
        assert_eq!(found("UserService/Register", &rs), vec!["auth"]);
    }

    #[test]
    fn qualified_names() {
        assert_eq!(found("orders.Orders/Get", &[("o", "Orders")]), vec!["o"]);
        assert!(found("a.Orders/Get", &[("o", "b.Orders")]).is_empty());
        assert_eq!(found("a.Orders/Get", &[("o", "a.Orders")]), vec!["o"]);
    }

    #[test]
    fn own_service_and_empty_names_skipped() {
        assert!(found("UserService/Verify", &[("gw", "UserService")]).is_empty());
        assert!(!same_service("", ""));
    }

    #[test]
    fn service_suffix_is_optional() {
        assert_eq!(
            found("RateService/GetRates", &[("rate", "Rate")]),
            vec!["rate"]
        );
        assert!(!same_service("Service", "S"));
    }

    #[test]
    fn unassigned_receiver_skipped() {
        assert!(found("EmailService/Send", &[("", "EmailService")]).is_empty());
    }

    #[test]
    fn several_services_sorted() {
        let rs = [("z", "S"), ("a", "S"), ("m", "T")];
        assert_eq!(found("S/M", &rs), vec!["a", "z"]);
    }

    #[test]
    fn fact_names_rule_and_target() {
        let r = point(MessageRole::Consumer, "auth", "UserService");
        let f = static_fact(&r, "UserService/Register");
        assert_eq!((f.tool.as_str(), f.args.as_str()), ("static", "service"));
        assert_eq!(f.text, "auth | UserService/ <- UserService/Register");
    }
}
