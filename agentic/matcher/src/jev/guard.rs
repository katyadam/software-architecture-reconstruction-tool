//! Own-service guard: a pick of the caller's own service needs a fact about
//! the object the call is made on.

use agent_loop::Guard;
use agentic_models::Fact;

use super::{Pick, Target};

/// Tools whose facts describe the call's object.
pub const CALLER_SIDE: &[&str] = &["receiver", "open", "imports"];

pub struct OwnService<'a> {
    own: &'a str,
    /// Names the tools, so changing them changes the prompt hash.
    id: String,
}

impl<'a> OwnService<'a> {
    pub fn new(own: &'a str) -> Self {
        Self {
            own,
            id: format!("own-service:{}", CALLER_SIDE.join(",")),
        }
    }
}

impl Guard<Pick> for OwnService<'_> {
    fn id(&self) -> &str {
        &self.id
    }

    fn evidence(&self, answer: &Pick) -> Option<&[&str]> {
        match answer {
            Some(Target::Point(service)) if service == self.own => Some(CALLER_SIDE),
            _ => None,
        }
    }
}

/// A pick of `own` with no caller-side fact.
pub fn unbacked(picked: &str, own: &str, facts: &[Fact]) -> bool {
    picked == own && !facts.iter().any(|f| CALLER_SIDE.contains(&f.tool.as_str()))
}
