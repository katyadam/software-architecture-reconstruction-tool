//! The port that a Spring module listens on.

use models::placeholders::{Properties, expand_known};

/// Mark a part of a file that only a profile uses.
const PROFILE_KEYS: &[&str] = &["spring.config.activate.on-profile", "spring.profiles"];

/// The port that `props` set; `None` if its value is not known or can be that of a profile.
pub fn server_port(props: &Properties) -> Option<String> {
    if PROFILE_KEYS.iter().any(|key| props.contains_key(*key)) {
        return None;
    }
    let port = expand_known(props.get("server.port")?, Some(props));
    port.parse::<u16>().is_ok().then_some(port)
}
