//! The port that a Spring module listens on.

use models::placeholders::{Properties, expand_known};

/// Spring Boot listens here if no setting tells a port.
const DEFAULT: &str = "8080";

/// The port of a module with `props`; `None` if its value is not known.
pub fn server_port(props: &Properties) -> Option<String> {
    let raw = props.get("server.port").map_or(DEFAULT, String::as_str);
    let port = expand_known(raw, Some(props));
    port.parse::<u16>().is_ok().then_some(port)
}
