use models::{Namespace, ParsedCallable};

use crate::callables::CallableLookup;
use crate::{matcher::find_closest_callable_impl, symbolic::VarType};

#[derive(Clone, Default)]
pub struct JavaCallableMatcher {}

impl JavaCallableMatcher {
    pub fn new() -> Self {
        Self {}
    }
}

impl crate::matcher::CallableMatcher for JavaCallableMatcher {
    fn find_closest_callable(
        &self,
        callables: &dyn CallableLookup,
        name: &str,
        params: &[VarType],
    ) -> Option<String> {
        find_closest_callable_impl(callables, name, params)
    }

    fn keeps_partial_values(&self) -> bool {
        true
    }

    /// Every object has these methods, so the name says nothing about the class.
    fn can_run(&self, name: &str, receiver: &VarType, callee: &ParsedCallable) -> bool {
        let (Namespace::Class(class) | Namespace::Module(class)) = &callee.metadata.namespace;
        !matches!(name, "toString" | "hashCode" | "equals" | "clone")
            || receiver
                .as_deref()
                .is_some_and(|receiver| simple_name(receiver) == simple_name(class))
    }

    fn clone_box(&self) -> Box<dyn crate::matcher::CallableMatcher> {
        Box::new(self.clone())
    }
}

/// `a.Outer.Inner<T>` -> `Inner`
pub fn simple_name(written: &str) -> &str {
    let raw = written.split('<').next().unwrap_or(written);
    raw.rsplit('.').next().unwrap_or(raw)
}

/// Full header in Java is meant by the whole method header without accessibility specifier and parameters names
pub fn java_convert_full_header_to_mangled_name(header: &str) -> String {
    let open_paren = header.find('(').expect("Invalid method header");
    let close_paren = header.rfind(')').expect("Invalid method header");

    let prefix = header[..open_paren].trim();
    let params = header[open_paren + 1..close_paren].trim();

    let mangled_params = if params.is_empty() {
        String::new()
    } else {
        split_params(params)
            .into_iter()
            .map(|p| extract_param_type(&p))
            .collect::<Vec<_>>()
            .join(",")
    };

    format!("{}({})", prefix, mangled_params)
}

fn split_params(params: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut depth = 0;
    let mut start = 0;

    for (i, c) in params.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            ',' if depth == 0 => {
                result.push(params[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }

    result.push(params[start..].trim().to_string());
    result
}

fn extract_param_type(param: &str) -> String {
    // Remove annotations and 'final'
    let tokens: Vec<&str> = param
        .split_whitespace()
        .filter(|t| !t.starts_with('@') && *t != "final")
        .collect();

    // Last token is parameter name; a piece with no tokens left (empty, or only
    // annotations / `final`, e.g. from a comma inside an annotation string) has no type.
    match tokens.split_last() {
        Some((_name, type_tokens)) => type_tokens.join(" "),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_param_yields_empty_type() {
        assert_eq!(extract_param_type(""), "");
        assert_eq!(extract_param_type("   "), "");
    }

    #[test]
    fn annotation_only_param_yields_empty_type() {
        assert_eq!(extract_param_type("@Nonnull"), "");
        assert_eq!(extract_param_type("@Nonnull @Value(\"x\")"), "");
    }

    #[test]
    fn final_only_param_yields_empty_type() {
        assert_eq!(extract_param_type("final"), "");
        assert_eq!(extract_param_type("@Nonnull final"), "");
    }

    #[test]
    fn single_remaining_token_yields_empty_type() {
        assert_eq!(extract_param_type("@Nonnull final name"), "");
    }

    #[test]
    fn regular_param_keeps_type() {
        assert_eq!(
            extract_param_type("@Nonnull final List<String> names"),
            "List<String>"
        );
    }

    #[test]
    fn comma_inside_annotation_string_does_not_panic() {
        // Shape of datahub's PlatformEventGeneratorHook constructor: the comma
        // inside the SpEL literal makes split_params yield an annotation-only piece.
        let header = "PlatformEventGeneratorHook( @Nonnull @Value(\"#{'${entityChangeEvents.entityExclusions}'.split(',')}\") List<String> entityExclusions, @Value(\"${entityService.syncIngestStamping:false}\") final boolean syncIngestStampingEnabled)";
        let mangled = java_convert_full_header_to_mangled_name(header);
        assert!(mangled.starts_with("PlatformEventGeneratorHook("));
        assert!(mangled.ends_with(",boolean)"));
    }
}
