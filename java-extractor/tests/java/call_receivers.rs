use java_extractor::extraction::{
    assignments::map::get_assignments_map,
    calls::{evaluator::evaluate_invocations, extractor::CallStatementsExtractor},
    extractor::Extractor,
};

use crate::java::utils::get_tree;

const SHADOWED_FIELD: &str = r#"
public class Request {
    private int requestState;
    private String reviewerId;

    public void update( RequestState requestState, KeycloakId reviewerId ) {
        this.requestState = requestState.getValue();
        this.reviewerId = reviewerId.toString();
    }
}
"#;

fn receiver_types() -> Vec<(String, Option<String>)> {
    let tree = get_tree(SHADOWED_FIELD);
    let mut calls = CallStatementsExtractor.extract(SHADOWED_FIELD, &tree, "Request.java");
    let assignments_map = get_assignments_map(&tree, SHADOWED_FIELD);
    evaluate_invocations(&mut calls, &assignments_map);
    calls
        .into_iter()
        .map(|call| (call.function_name, call.invoked_on))
        .collect()
}

/// A parameter shadows the field of the same name, whatever the order of the
/// assignments map (each call builds a map with a fresh hash seed).
#[test]
fn parameter_type_shadows_field_type() {
    let expected = vec![
        (
            "requestState.getValue()".to_string(),
            Some("RequestState".to_string()),
        ),
        (
            "reviewerId.toString()".to_string(),
            Some("KeycloakId".to_string()),
        ),
    ];
    for _ in 0..32 {
        assert_eq!(receiver_types(), expected);
    }
}
