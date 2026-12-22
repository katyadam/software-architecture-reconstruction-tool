pub mod grpc;
pub mod kafka;
pub mod rabbitmq;

/// Source form of a destination: a string literal keeps its quotes, so later
/// passes do not look it up as a name; other text loses its string syntax.
/// The `r`, `b` and `u` prefixes do not change the value, `f` does.
fn clean_value(raw: &str) -> String {
    let body = raw
        .trim()
        .trim_start_matches(['r', 'b', 'u', 'R', 'B', 'U']);
    statix::strings::literal_source(body)
        .unwrap_or_else(|| statix::strings::clean_python_string(raw))
}
