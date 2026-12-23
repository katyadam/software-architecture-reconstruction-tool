use models::Parameter;
use statix::util::{get_python_tree, node_text_without_comments};

fn split_top_level_commas(s: &str) -> Vec<String> {
    statix::strings::split_at_top_level(s, &[',', '\n'], &[('(', ')'), ('[', ']'), ('{', '}')])
}

/// By syntax tree: a `\` that ends a comment does not continue the line.
fn without_comments_and_continuations(parameters: &str) -> String {
    let code = format!("def f{parameters}: pass");
    let tree = get_python_tree(&code);
    let node = tree
        .root_node()
        .child(0)
        .and_then(|function| function.child_by_field_name("parameters"));
    node.map_or_else(
        || parameters.to_string(),
        |node| node_text_without_comments(node, &code),
    )
}

/// Parse a function parameter list like "(a: int = 3, b: str = Path(..., gt=0))"
pub fn parse_parameters(parameters_string: &str) -> Vec<Parameter> {
    // A line break separates parameters below, a continued line does not. Comments are none.
    let joined = parameters_string
        .contains(['\\', '#'])
        .then(|| without_comments_and_continuations(parameters_string));
    let parameters_string = joined.as_deref().unwrap_or(parameters_string);
    // Gracefully handle functions with no params: "()" or empty string
    let working_str = parameters_string
        .trim()
        .strip_prefix('(')
        .unwrap_or(parameters_string)
        .strip_suffix(')')
        .unwrap_or(parameters_string)
        .trim()
        .to_string();

    if working_str.is_empty() {
        return Vec::new();
    }

    split_top_level_commas(&working_str)
        .into_iter()
        .filter_map(|token| parse_field(&token))
        .collect()
}

/// Parse a single parameter expression into a `Parameter`.
pub fn parse_field(parameter_string: &str) -> Option<Parameter> {
    let s = parameter_string.trim();

    if s.is_empty() {
        return None;
    }

    // find first ':' and first '=' positions (if any)
    let colon_pos = s.find(':');
    let eq_pos = s.find('=');

    match (colon_pos, eq_pos) {
        (None, None) => {
            // bare parameter name
            Some(Parameter {
                name: s.to_string(),
                datatype: None,
                initial_value: None,
            })
        }
        (Some(colon), None) => {
            // "name: type"
            let name = s[..colon].trim().to_string();
            let dtype = s[colon + 1..].trim().to_string();
            Some(Parameter {
                name,
                datatype: Some(dtype),
                initial_value: None,
            })
        }
        (None, Some(eq)) => {
            // "name = default"
            let name = s[..eq].trim().to_string();
            let init = s[eq + 1..].trim().to_string();
            Some(Parameter {
                name,
                datatype: None,
                initial_value: Some(init),
            })
        }
        (Some(colon), Some(eq)) => {
            if colon < eq {
                // "name: type = default"
                let name = s[..colon].trim().to_string();
                let dtype = s[colon + 1..eq].trim().to_string();
                let init = s[eq + 1..].trim().to_string();
                Some(Parameter {
                    name,
                    datatype: Some(dtype),
                    initial_value: Some(init),
                })
            } else {
                // fallback, e.g. "name = something: weird"
                let name = s[..eq].trim().to_string();
                let init = s[eq + 1..].trim().to_string();
                Some(Parameter {
                    name,
                    datatype: None,
                    initial_value: Some(init),
                })
            }
        }
    }
}
