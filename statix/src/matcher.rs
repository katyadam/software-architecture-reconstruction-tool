use models::ParsedCallable;

use crate::callables::CallableLookup;
use crate::symbolic::VarType;
use crate::text_calls::TextMethod;

pub trait CallableMatcher {
    fn find_closest_callable(
        &self,
        callables: &dyn CallableLookup,
        name: &str,
        params: &[VarType],
    ) -> Option<String>;

    /// Does an unknown value leave the rest of a method known?
    // ponytail: Java only; the URL generators of Python and Go lose a call whose value is
    // joined without a plain literal, so they need that first.
    fn keeps_partial_values(&self) -> bool {
        false
    }

    /// Is a variable declared by its first assignment, for the whole function? Else by a
    /// declaration, for the block around it.
    fn assignment_declares(&self) -> bool {
        false
    }

    /// `text` with the values that `value_of` knows in its holes.
    fn fill_holes(&self, text: &str, _value_of: &dyn Fn(&str) -> Option<String>) -> String {
        text.to_string()
    }

    /// The code of a lookup of the environment variable `name`, for a hole.
    fn lookup_source(&self, name: &str) -> String {
        name.to_string()
    }

    /// The method `name` of the texts of the language, if it makes another text.
    fn text_method(&self, _name: &str) -> Option<TextMethod> {
        None
    }

    /// Can a call of `name` on an object of type `receiver` run `callee`, found by that name?
    fn can_run(&self, _name: &str, _receiver: &VarType, _callee: &ParsedCallable) -> bool {
        true
    }

    fn clone_box(&self) -> Box<dyn CallableMatcher>;
}

impl Clone for Box<dyn CallableMatcher> {
    fn clone(&self) -> Box<dyn CallableMatcher> {
        self.clone_box()
    }
}

/// Shared fallback matching logic used by both Java and Python matchers.
///
/// Picks the callable with the same name and arity that has the most matching
/// parameter types (an exact match matches them all). A candidate with zero
/// matching types still counts, so zero-param callees resolve correctly.
/// Ties go to the smallest key: `HashMap` order changes between runs (#62).
pub fn find_closest_callable_impl(
    callables: &dyn CallableLookup,
    name: &str,
    params: &[VarType],
) -> Option<String> {
    let mut highest: usize = 0;
    let mut winner: Option<String> = None;

    callables.visit_candidates(name, &mut |header, cur_params| {
        if cur_params.len() != params.len() {
            return;
        }
        let matched = params
            .iter()
            .zip(cur_params.iter())
            .filter(|(a, b)| a == b)
            .count();
        let current = winner.as_deref();
        if current.is_none_or(|w| matched > highest || (matched == highest && header < w)) {
            highest = matched;
            winner = Some(header.to_string());
        }
    });

    winner
}

/// Parse a callable header string into `(name, [param_types])`.
/// Handles generic brackets `<>` to avoid splitting on commas inside type parameters.
pub fn parse_callable_header_manual(header: &str) -> Option<(String, Vec<VarType>)> {
    let open_paren = header.find('(')?;
    let close_paren = header.rfind(')')?;

    let before_paren = header[..open_paren].trim();
    let name = before_paren.split_whitespace().last()?.to_string();

    let params_content = &header[open_paren + 1..close_paren];

    let mut params = Vec::new();
    let mut current_param = String::new();
    let mut bracket_depth = 0;

    for c in params_content.chars() {
        match c {
            '<' => {
                bracket_depth += 1;
                current_param.push(c);
            }
            '>' => {
                bracket_depth -= 1;
                current_param.push(c);
            }
            ',' if bracket_depth == 0 => {
                let p = current_param.trim();
                if !p.is_empty() {
                    params.push(Some(p.to_string()));
                }
                current_param.clear();
            }
            _ => current_param.push(c),
        }
    }

    let last_p = current_param.trim();
    if !last_p.is_empty() {
        params.push(Some(last_p.to_string()));
    }

    Some((name, params))
}
