//! Routing keys that a function from a table returns (#410).

use super::python_topic_expressions::{destinations, edges};

const PLACED: &str =
    "def placed(m):\n    if m:\n        return 'order.placed'\n    return None\n\n";
const TABLE: &str = "HANDLERS = {'a': placed}\n\n";
const RUN: &str = "def run(channel, key, m):\n    handler = HANDLERS.get(key)\n    channel.basic_publish('events', handler(m), b'')\n";

/// The keys that `files` send to the exchange `events`, the first one `svc/main.py`.
fn keys(main: &str, others: &[(&str, &str)]) -> Vec<String> {
    let files = [&[("svc/main.py", main)], others].concat();
    let edges = edges(&files, &[]).into_iter();
    let known = edges.filter(|edge| edge.unresolved.is_empty());
    let mut keys: Vec<_> = known.filter_map(|edge| edge.routing_key).collect();
    keys.sort();
    keys.dedup();
    keys
}

fn check(main: &str, expected: &[&str]) {
    assert_eq!(keys(main, &[]), expected, "{main}");
}

#[test]
fn each_entry_counts() {
    let base = format!("{PLACED}{TABLE}{RUN}");
    let direct = base.replace("handler(m)", "HANDLERS[key](m)");
    let typed = "HANDLERS: dict[str, Callable] = {\n    Kind.A: placed,  # first\n}\n\n";
    let asynchronous = base
        .replace("def ", "async def ")
        .replace("handler(m)", "await handler(m)");
    for main in [
        base.clone(),
        base.replace("HANDLERS.get(key)", "HANDLERS[m['type']]"),
        direct.clone(),
        direct.replace("HANDLERS[key](m)", "HANDLERS.get(key)(m)"),
        base.replace(TABLE, typed),
        asynchronous,
    ] {
        check(&main, &["order.placed"]);
    }
    let two = "def low(m):\n    return 'stock.low'\n\nHANDLERS = {'a': placed, 'b': low}\n\n";
    check(&base.replace(TABLE, two), &["order.placed", "stock.low"]);
}

#[test]
fn unknown_entries_add_nothing() {
    let free = "def free(m):\n    if m:\n        return m['key']\n    return 'stock.low'\n\n";
    let table = "HANDLERS = {'a': placed, 'b': free, 'c': other, 'd': lambda m: m}\n\n";
    check(
        &format!("{PLACED}{free}{table}{RUN}"),
        &["order.placed", "stock.low"],
    );
    let others = "HANDLERS = {'c': other, 'd': lambda m: m}\n\n";
    check(&format!("{PLACED}{others}{RUN}"), &[]);
}

#[test]
fn changed_tables_are_unknown() {
    for change in [
        "HANDLERS['b'] = other\n",
        "HANDLERS.update(more)\n",
        "del HANDLERS['a']\n",
        "HANDLERS = {}\n",
        "OTHER = HANDLERS\n",
        "def add(k, f):\n    HANDLERS[k] = f\n\n",
        "def reset():\n    global HANDLERS\n    HANDLERS = {}\n\n",
    ] {
        check(&format!("{PLACED}{TABLE}{change}{RUN}"), &[]);
    }
}

#[test]
fn other_variables_are_no_table() {
    let base = format!("{PLACED}{TABLE}{RUN}");
    for main in [
        base.replace("run(channel, key, m)", "run(channel, key, m, HANDLERS)"),
        base.replace(
            "    channel.basic",
            "    handler = load()\n    channel.basic",
        ),
        base.replace("run(channel, key, m)", "run(channel, key, m, handler)"),
        base.replace("HANDLERS.get(key)", "HANDLERS.pop(key)"),
    ] {
        check(&main, &[]);
    }
}

#[test]
fn imported_tables() {
    let main = format!("from handlers import HANDLERS\n\n{RUN}");
    let table = format!("{PLACED}{TABLE}");
    let handlers = ("svc/handlers.py", table.as_str());
    let other =
        "def low(m):\n    return 'stock.low'\n\nHANDLERS = {'a': low}\nHANDLERS['b'] = low\n";
    assert_eq!(
        keys(&main, &[handlers, ("svc/other.py", other)]),
        ["order.placed"]
    );
    let change = "import handlers\n\nhandlers.HANDLERS['a'] = None\n";
    assert!(keys(&main, &[handlers, ("svc/change.py", change)]).is_empty());
}

/// Tables whose functions call the entries again end, and soon.
#[test]
fn recursive_tables_end() {
    let count = 40;
    let functions = (0..count).map(|i| {
        format!(
            "def h{i}(m):\n    handler = HANDLERS.get(m)\n    return handler(m) + handler(m)\n\n"
        )
    });
    let entries: String = (0..count).map(|i| format!("'{i}': h{i}, ")).collect();
    let code = format!(
        "{}HANDLERS = {{{entries}}}\n\n{RUN}",
        functions.collect::<String>()
    );
    assert!(destinations(edges(&[("svc/main.py", &code)], &[])).len() < 10);

    // Each table calls the next one.
    let chain = (0..25).map(|i| {
        let next = i + 1;
        format!("def f{i}(m):\n    return T{next}[m](m)\n\nT{i} = {{'a': f{i}, 'b': f{i}, 'c': f{i}}}\n\n")
    });
    let end = "def f25(m):\n    return 'order.placed'\n\nT25 = {'a': f25}\n\n";
    let code = format!(
        "{}{end}{}",
        chain.collect::<String>(),
        RUN.replace("HANDLERS", "T0")
    );
    let _ends = edges(&[("svc/main.py", &code)], &[]);
}
