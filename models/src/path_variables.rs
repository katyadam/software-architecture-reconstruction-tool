//! Variables of endpoint paths against the unknown values of a call.

/// True when endpoint path `a` fits `call` better than `b`: a variable where the call has an
/// unknown value and `b` a fixed text, and the same in all other segments. The paths align at the
/// end, as the start of a call can be a lost prefix or the base url.
pub fn fits_unknown_better(call: &[&str], a: &[&str], b: &[&str]) -> bool {
    let mut better = false;
    let mut values = call.iter().rev();
    let mut pairs = a.iter().rev().zip(b.iter().rev());
    a.len() == b.len()
        && pairs.all(|(x, y)| {
            let unknown = values
                .next()
                .and_then(|v| hole(v))
                .is_some_and(|v| !is_constant(v));
            let is_fixed = !y.contains(['{', '}']) && !y.starts_with([':', '*']);
            let wins = unknown && is_variable(x) && is_fixed;
            better |= wins;
            wins || x == y || is_variable(x) && is_variable(y)
        })
        && better
}

/// True for `Paths.CANCEL` and `Action.CANCEL.path()`: a fixed text, only not known here.
fn is_constant(name: &str) -> bool {
    name.split('.')
        .any(|part| part.starts_with(char::is_uppercase) && !part.contains(char::is_lowercase))
}

/// True for an endpoint segment that takes any one value: `{id}`, `{id:[0-9]+}` or `:id`, but not
/// `{id}.json`, a list `{kind:a|b}`, nor a rest of the path like `**`, `{path:.*}`, `{path:path}`,
/// `{rest...}`.
fn is_variable(seg: &str) -> bool {
    let Some(inner) = seg.strip_prefix(':').or_else(|| hole(seg)) else {
        return false;
    };
    let (name, rule) = inner.split_once(':').unwrap_or((inner, ""));
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    !name.is_empty()
        && !is_constant(name)
        && name.chars().all(is_word)
        && rule != "path"
        && ![".*", ".+", "|"].iter().any(|part| rule.contains(part))
}

/// Text inside a hole that is the whole segment: `{id}`, but not `{a}-{b}`.
fn hole(seg: &str) -> Option<&str> {
    let inner = seg.strip_prefix('{')?.strip_suffix('}')?;
    let mut depth = 0;
    let mut is_inside = |c| {
        depth += i32::from(c == '{') - i32::from(c == '}');
        depth >= 0
    };
    inner.chars().all(&mut is_inside).then_some(inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn better(call: &str, a: &str, b: &str) -> bool {
        let [call, a, b] = [call, a, b].map(|p| p.split('/').collect::<Vec<_>>());
        fits_unknown_better(&call, &a, &b)
    }

    #[test]
    fn variable_beats_fixed_text_for_an_unknown_value() {
        for (call, a, b) in [
            ("order/{x}", "order/{id}", "order/admin"),
            ("order/{o.getId()}", "order/{id}", "order/admin"),
            ("order/{Order.id}", "order/{id}", "order/admin"),
            ("order/{x}", "order/:id", "order/admin"),
            ("order/{x}", "order/{id:[0-9]{3}}", "order/admin"),
            ("order/{x}", "order/{id:int}", "order/v1.0"),
            ("order/{x}", "order/{id}", "order/all:close"),
            ("{x}/{y}", "{a}/{b}", "one/two"),
            ("{x}/{y}", "{a}/{b}", "one/{c}"),
            ("{x}/{y}", "{a}/two", "one/two"),
            // Lost prefix of the call.
            ("v3/order/{x}", "order/{id}", "order/admin"),
        ] {
            assert!(better(call, a, b), "{call} {a} {b}");
            assert!(!better(call, b, a), "{call} {b} {a}");
        }
    }

    #[test]
    fn neither_is_better() {
        for (call, a, b) in [
            // Known or partly known value.
            ("order/admin", "order/{id}", "order/admin"),
            ("order-{x}", "{id}", "order-admin"),
            ("v{n}/order", "{version}/order", "v1/order"),
            ("{a}.json", "{file}", "all.json"),
            ("{a}-{b}", "{id}", "one-two"),
            ("order/{Paths.CANCEL}", "order/{id}", "order/cancel"),
            (
                "order/{Action.CANCEL.getPath()}",
                "order/{id}",
                "order/cancel",
            ),
            ("order/{x}", "order/{CANCEL_PATH}", "order/admin"),
            ("order/{ORDER_PATH_2}", "order/{id}", "order/cancel"),
            // Better in one segment, other in the next.
            ("{x}/{y}", "{a}/two", "one/{b}"),
            ("{x}/{y}", "{a}/two", "one/three"),
            // The rest of a path, or more than a variable.
            ("order/{x}", "order/**", "order/admin"),
            ("order/{x}", "order/*", "order/admin"),
            ("order/{x}", "order/{path:.*}", "order/admin"),
            ("order/{x}", "order/{path:path}", "order/admin"),
            ("order/{x}", "order/{kind:card|cash}", "order/admin"),
            ("order/{x}", "order/{rest...}", "order/admin"),
            ("order/{x}", "order/{*rest}", "order/admin"),
            ("order/{x}", "order/{id}.json", "order/admin"),
            ("order/{x}", "order/{id:[0-9]+}-{b}", "order/admin"),
            ("order/{x}", "order/{id}", "order/{id}.json"),
            ("order/{x}", "order/{id}", "order/*path"),
            ("order/{x}", "order/{id}", "order/{name}"),
            ("order/{x}", "order/{id}", "admin"),
            // No value of the call there.
            ("order", "{tenant}/order", "api/order"),
        ] {
            assert!(!better(call, a, b), "{call} {a} {b}");
            assert!(!better(call, b, a), "{call} {b} {a}");
        }
    }
}
