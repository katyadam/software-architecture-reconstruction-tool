//! Routing keys that a function from a table returns (#410).

use super::python_topic_expressions::{destinations, edges};

const PLACED: &str =
    "def placed(m):\n    if m:\n        return 'order.placed'\n    return None\n\n";
const TABLE: &str = "HANDLERS = {'a': placed}\n\n";
const RUN: &str = "def run(channel, key, m):\n    handler = HANDLERS.get(key)\n    channel.basic_publish('events', handler(m), b'')\n";

/// The keys that `main` sends.
fn keys(main: &str) -> Vec<String> {
    let edges = edges(&[("svc/main.py", main)], &[]).into_iter();
    let known = edges.filter(|edge| edge.unresolved.is_empty());
    let mut keys: Vec<_> = known.filter_map(|edge| edge.routing_key).collect();
    keys.sort();
    keys.dedup();
    keys
}

fn check(main: &str, expected: &[&str]) {
    assert_eq!(keys(main), expected, "{main}");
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
        base.replace("channel.basic", "return channel.basic"),
        base.replace(
            "'events', handler(m), b''",
            "exchange='events', routing_key=handler(m)",
        ),
        asynchronous,
    ] {
        check(&main, &["order.placed"]);
    }
    let two = "def low(m):\n    return 'stock.low'\n\nHANDLERS = {'a': placed, 'b': low}\n\n";
    let two = base.replace(TABLE, two);
    check(&two, &["order.placed", "stock.low"]);
    check(&two.replace("(key)", "('a')"), &["order.placed"]);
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
        "del HANDLERS['a'], HANDLERS['b']\n",
        "HANDLERS |= more\n",
        "OTHER = HANDLERS = {'a': other}\n",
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
fn each_function_has_its_table() {
    let low = "def low(m):\n    return 'stock.low'\n\n";
    let class = |name: &str, table: &str| {
        let run = RUN
            .replace("HANDLERS", table)
            .replace("channel, key", "self, channel, key");
        format!(
            "class {name}:\n    {}\n\n",
            run.trim().replace('\n', "\n    ")
        )
    };
    let tables = "HANDLERS = {'a': placed}\nLOW = {'b': low}\n\n";
    let two = class("A", "HANDLERS") + &class("B", "LOW");
    check(
        &format!("{PLACED}{low}{tables}{two}"),
        &["order.placed", "stock.low"],
    );
    let attribute = "class Stock:\n    HANDLERS = {'b': low}\n\n";
    check(
        &format!("{PLACED}{low}{TABLE}{RUN}{attribute}"),
        &["order.placed"],
    );
    let inner = "def make(HANDLERS):\n    def run(channel, key, m):\n        channel.basic_publish('events', HANDLERS[key](m), b'')\n    return run\n";
    check(&format!("{PLACED}{TABLE}{inner}"), &[]);
}

/// What the call of an entry gives stays with that call.
#[test]
fn other_code_keeps_its_values() {
    let run = RUN.replace("'events'", "'other'");
    let inner =
        "    def inner(handler, m):\n        channel.basic_publish('events', handler(m), b'')\n";
    let code = format!("{PLACED}{TABLE}{run}{inner}");
    let sent = edges(&[("svc/main.py", &code)], &[]);
    let mut events = sent
        .iter()
        .filter(|e| e.exchange.as_deref() == Some("events"));
    assert!(events.all(|edge| !edge.unresolved.is_empty()));

    let result = "def a(m):\n    return True\n\ndef b(m):\n    return None\n\nHANDLERS = {'a': a, 'b': b}\n\n";
    let branch = "def run(channel, key, m):\n    if HANDLERS[key](m):\n        k = 'x'\n    else:\n        k = 'y'\n    channel.basic_publish('events', k, b'')\n";
    check(&format!("{result}{branch}"), &["x", "y"]);

    let caught = "def run(channel, key, m):\n    k = m['k']\n    try:\n        k = 'x'\n    except Exception:\n        print(HANDLERS[key](m))\n    channel.basic_publish('events', k, b'')\n";
    check(&format!("{PLACED}{TABLE}{caught}"), &["x"]);
}

/// An entry that calls the table, and a table that is too large to run each time.
#[test]
fn odd_tables_are_unknown() {
    let own = "HANDLERS = {'a': HANDLERS['a'](1)}\n\n";
    check(&format!("{PLACED}{own}{RUN}"), &[]);
    let entries: String = (0..65).map(|i| format!("'{i}': placed, ")).collect();
    check(&format!("{PLACED}HANDLERS = {{{entries}}}\n\n{RUN}"), &[]);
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
    check(&code, &["order.placed"]);

    // Calls in the arguments of others.
    let nested = "HANDLERS['a'](".repeat(30) + "m" + &")".repeat(30);
    let table = "HANDLERS = {'a': placed, 'b': placed, 'c': placed}\n\n";
    let run = RUN.replace("handler(m)", &nested);
    assert!(keys(&format!("{PLACED}{table}{run}")).is_empty());
}
