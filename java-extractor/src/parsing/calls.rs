pub fn extract_invoked_object(call: &str) -> Option<&str> {
    let callee = call.split_once('(')?.0;
    let dot_pos = callee.rfind('.')?;
    Some(&callee[..dot_pos])
}

/// Splits `receiver.name(args)` into `(receiver, name)`, matching the final
/// argument list's parens so chained receivers (`a.get().uri(x)`) stay whole.
/// Receiver is `""` for an unqualified call. Parens in string and character literals
/// are skipped.
pub fn split_receiver_and_name(call: &str) -> Option<(&str, &str)> {
    let open = final_args_open_paren(call)?;
    let callee = call[..open].trim_end();
    match callee.rfind('.') {
        Some(dot) => Some((callee[..dot].trim(), callee[dot + 1..].trim())),
        None => Some(("", callee.trim())),
    }
}

const TEXT_BLOCK: &str = "\"\"\"";

/// Byte index of the `(` matching the trailing `)` of `call`.
fn final_args_open_paren(call: &str) -> Option<usize> {
    let call = call.trim_end();
    if !call.ends_with(')') {
        return None;
    }
    let bytes = call.as_bytes();
    let mut depth = 0usize;
    let mut quote = None;
    let mut end = bytes.len();
    while let Some(i) = end.checked_sub(1) {
        end = i;
        match (quote, bytes[i]) {
            (None, _) if bytes[..=i].ends_with(TEXT_BLOCK.as_bytes()) => {
                let mut before = call[..i - 2].rmatch_indices(TEXT_BLOCK);
                end = before.find(|(at, _)| !call[..*at].ends_with('\\'))?.0;
            }
            // Backwards, the first quote without a `\` is the opening one.
            (Some(open), byte) => {
                if byte == open && (i == 0 || bytes[i - 1] != b'\\') {
                    quote = None;
                }
            }
            (None, byte @ (b'"' | b'\'')) => quote = Some(byte),
            (None, b')') => depth += 1,
            (None, b'(') => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::split_receiver_and_name as split;

    #[test]
    fn plain_call() {
        assert_eq!(
            split("restTemplate.getForObject(url, X.class)"),
            Some(("restTemplate", "getForObject"))
        );
    }

    #[test]
    fn unqualified_call() {
        assert_eq!(split("foo(1)"), Some(("", "foo")));
    }

    #[test]
    fn chained_receiver() {
        assert_eq!(
            split("restTemplate.getForEntity(u, X.class).getBody()"),
            Some(("restTemplate.getForEntity(u, X.class)", "getBody"))
        );
        assert_eq!(
            split("webClient.get().uri(\"http://x/\" + id)"),
            Some(("webClient.get()", "uri"))
        );
    }

    #[test]
    fn multi_line_chain() {
        assert_eq!(
            split("webClientBuilder.build()\n            .get()\n            .uri(h + \"p\", ids)"),
            Some(("webClientBuilder.build()\n            .get()", "uri"))
        );
    }

    #[test]
    fn parens_inside_args() {
        assert_eq!(
            split("t.getForObject(\"http://x/(y\" + f(a, g(b)), X.class)"),
            Some(("t", "getForObject"))
        );
    }

    #[test]
    fn quotes_in_literals() {
        for argument in [
            r#""a" + '"'"#,
            "'('",
            r"')' + '\\'",
            r#""it's (" + '\''"#,
            r#""""{"a": "it's ("}""", "", ')'"#,
            r#""""a \""" (""""#,
            r#"größe + "ö""#,
            r#""a\"(" + "b\\""#,
        ] {
            assert_eq!(split(&format!("t.get({argument})")), Some(("t", "get")));
        }
    }

    #[test]
    fn not_a_call() {
        assert_eq!(split("foo"), None);
    }
}
