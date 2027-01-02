//! RabbitMQ bindings in a loop over a table, such as the keys of a map of handlers, that a caller
//! passes or a struct field keeps: one binding for each entry.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use models::{MessageEdge, MessageRole, placeholders::OPEN};

use super::{FileSnapshot, open_keys::with_open_keys};
use crate::extraction::{
    at,
    project_types::{
        bindings::{Binding, binding, is_given_away},
        project::{Place, Project},
    },
    reverse_proxies::values::Unknown,
    shared::{operands, walk_named},
    source_form::source_form,
};

/// Names of what a call of `QueueBind` reads: the table of the loop, and two arguments.
const NAMES: [&str; 3] = ["table", "exchange", "queue"];
/// Behind each key in the text of a table.
const END: char = '\n';
/// Most steps from a name to its table.
const BUDGET: usize = 16;

/// By function and arguments of a `QueueBind` in a loop, the texts for each way to run it.
pub(super) type Loops = HashMap<(String, Vec<String>), Ways>;
type Ways = BTreeSet<BTreeMap<String, String>>;

/// `edge` once for each key that a loop gives it, and as it is if there can be others.
pub(super) fn with_keys(edge: &MessageEdge, file: &FileSnapshot) -> Vec<MessageEdge> {
    let arguments = edge.call_arguments.iter().map(|a| a.value.clone());
    let place = (edge.function_hash.clone(), arguments.collect());
    let Some(ways) = (file.loops.get(&place)).filter(|_| edge.role == MessageRole::Binding) else {
        return with_open_keys(edge, file);
    };
    let [table, exchange, queue] = NAMES;
    let is_open = ways.is_empty() || !ways.iter().all(|way| way.contains_key(table));
    let mut edges = Vec::from_iter(is_open.then(|| edge.clone()));
    for way in ways {
        let text = |name| way.get(name).map(|text| source_form(text, true));
        let keys = way.get(table).map(|keys| keys.split_terminator(END));
        edges.extend(keys.into_iter().flatten().map(|key| MessageEdge {
            exchange: text(exchange).or(edge.exchange.clone()),
            queue: text(queue).or(edge.queue.clone()),
            // None if code deletes some: a guess would be wrong.
            routing_key: (!key.is_empty()).then(|| source_form(key, true)),
            ..edge.clone()
        }));
    }
    edges
}

impl<'a> Project<'a> {
    /// The calls of `QueueBind` in a file whose keys come from tables.
    pub(super) fn loops(&'a self, file: usize) -> Loops {
        let calls = self.records[file].call_statements.iter();
        let binds = calls.filter(|call| call.metadata.function_name.ends_with(".QueueBind"));
        let found = binds.filter_map(|call| {
            let (file, place) = (self.source(file)?, at(call));
            let root = file.tree.root_node();
            let node = root.descendant_for_byte_range(place.0 as usize, place.1 as usize)?;
            let ways = self.loop_around(Place { node, file })?;
            let arguments = call.metadata.arguments.iter().map(|a| a.value.clone());
            let hash = call.metadata.enclosing_function_hash.clone()?;
            Some(((hash, arguments.collect()), ways))
        });
        found.collect()
    }

    /// The texts of the table that gives a part of the key of `call`, and of its other arguments.
    fn loop_around(&'a self, call: Place<'a>) -> Option<Ways> {
        let arguments = call.arguments();
        let &[queue, key, exchange, ..] = &arguments[..] else {
            return None;
        };
        let table = table_of(key)?;
        let all = NAMES.into_iter().zip([table, exchange, queue]);
        let object = table.field("operand");
        let datatype = object.and_then(|object| self.type_of(object));
        let makers = match &datatype {
            Some(datatype) => {
                let object = object.map(Place::text);
                let own = all.filter(|(_, of)| of.field("operand").map(Place::text) == object);
                // A consumer of the same field stands for the queue of each struct.
                let own = own.filter(|(_, of)| of.node != queue.node || !self.is_consumed(queue));
                let fields = own.filter_map(|(name, of)| Some((name, of.field("field")?.text())));
                let mut makers = self.makers(&(datatype.clone(), fields.collect()));
                makers.retain(|(.., given)| given.contains_key(NAMES[0]));
                // Which struct gets an entry that is set later is not known.
                let set = self.changes(table)?.into_iter();
                makers.extend(set.map(|at| (at, None, [(NAMES[0], at)].into())));
                makers
            }
            None => vec![(call, None, all.collect())],
        };
        Some(self.ways(makers, |name, value, callers| {
            // The calls of the function with the loop.
            let own = if datatype.is_none() { callers } else { &[] };
            let text = match name == NAMES[0] {
                true => self.keys(value, callers, (key, &[own, &[table]].concat()), BUDGET),
                false => self.text(value, callers),
            };
            text.and_then(|t| (!t.contains(OPEN)).then_some(t).ok_or(Unknown::Value))
        }))
    }

    fn is_consumed(&self, queue: Place) -> bool {
        let files = self.files_in(&queue.file.dir()).iter();
        let mut calls = files.flat_map(|at| &self.records[*at].call_statements);
        calls.any(|call| {
            let is_consumer = call.metadata.function_name.contains(".Consume");
            is_consumer && call.raw_arguments.iter().any(|a| a == queue.text())
        })
    }

    /// The text of the key `of.0` for each entry of `table`, read with `of.1` and the entry.
    fn keys(
        &'a self,
        table: Place<'a>,
        callers: &[Place<'a>],
        of: (Place<'a>, &[Place<'a>]),
        budget: usize,
    ) -> Result<String, Unknown<'a>> {
        let budget = budget.checked_sub(1).ok_or(Unknown::Value)?;
        let text = |entry| match self.text(of.0, &[of.1, &[entry], callers].concat()) {
            Ok(text) if !text.contains(OPEN) => Ok(format!("{text}{END}")),
            Err(Unknown::Caller) => Err(Unknown::Caller),
            _ => Ok(String::new()),
        };
        match table.node.kind() {
            "index_expression" => text(table),
            "call_expression" if table.text().starts_with("make(") => Ok(String::new()),
            "composite_literal" => {
                let entries = operands(table.field("body").ok_or(Unknown::Value)?.node);
                entries.into_iter().map(|e| text(table.at(e))).collect()
            }
            "identifier" if !is_given_away(table.node, &table.file.code) => {
                let (next, inside) = self.value_of_name(table, callers, BUDGET)?;
                let Some(set) = self.changes(table) else {
                    return Ok(END.to_string());
                };
                let set: Result<String, _> = set.into_iter().map(text).collect();
                Ok(self.keys(next, &inside, of, budget)? + &set?)
            }
            _ => Err(Unknown::Value),
        }
    }

    /// The entries `table["key"]` that code sets; `None` if it deletes some.
    fn changes(&'a self, table: Place<'a>) -> Option<Vec<Place<'a>>> {
        let what = |of: Place<'a>| {
            let holder = of.field("operand").and_then(|o| self.type_of(o));
            let bound = holder.is_none().then(|| binding(of.node, &of.file.code));
            (of.field("field").unwrap_or(of).text(), holder, bound)
        };
        let (own, start) = (what(table), table.node.start_byte());
        // What comes after the use of a variable is no entry yet.
        let is_outer = matches!(own.2, None | Some(Binding::Outer));
        let is_table = |of: Place<'a>| {
            let is_entry = is_outer || of.node.start_byte() < start;
            is_entry && of.text().ends_with(own.0) && what(of) == own
        };
        let (mut set, mut is_changed) = (Vec::new(), false);
        let dir = table.file.dir();
        for file in self.files_seeing(&dir).filter_map(|at| self.source(at)) {
            walk_named(file.tree.root_node(), &mut |node| {
                let place = Place { node, file };
                let callee = place.field("function").map(Place::text);
                let list = node.parent().filter(|_| node.kind() == "index_expression");
                let left = list.and_then(|list| list.parent()?.child_by_field_name("left"));
                if left.is_some() && left == list && place.field("operand").is_some_and(is_table) {
                    set.push(place);
                } else if matches!(callee, Some("delete" | "clear")) {
                    is_changed |= place.arguments().first().is_some_and(|of| is_table(*of));
                }
            });
        }
        (!is_changed).then_some(set)
    }
}

/// The table of the loop that gives a part of `key`.
fn table_of(key: Place<'_>) -> Option<Place<'_>> {
    let (mut pending, mut steps) = (vec![key.node], 0..BUDGET);
    while let Some(value) = pending.pop().filter(|_| steps.next().is_some()) {
        let mut table = None;
        walk_named(value, &mut |node| {
            if node.kind() == "identifier" {
                match binding(node, &key.file.code) {
                    Binding::Item(of, _) => table = Some(of),
                    Binding::Local { value, .. } => pending.extend(value),
                    _ => {}
                }
            }
        });
        if let Some(table) = table {
            return Some(key.at(table));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use super::super::resolve_message_edges;
    use crate::extraction::{extract_syntactic, identify, resolve_package_constants};

    const BROKER: &str = "type broker struct {\n\tqueue string\n\thandlers map[string]handler\n}\n
func (b *broker) consume(handlers map[string]handler) { b.handlers = handlers; b.subscribe(nil) }
func (b *broker) subscribe(ch *amqp.Channel) { for key := range b.handlers { ch.QueueBind(\"q\", key, \"x\", false, nil) } }
func listen(ch *amqp.Channel, q string, table map[string]handler) { for key := range table { ch.QueueBind(q, \"v1.\" + key, \"x\", false, nil) } }
";

    /// Queue and key of each binding in a package with `BROKER` and `code`.
    fn bound(code: &str) -> Vec<String> {
        // Files are read again from the disk.
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "loop-keys-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("main.go");
        let code = format!(
            "package main\n\nimport amqp \"github.com/rabbitmq/amqp091-go\"\n\n{BROKER}\n{code}\n"
        );
        std::fs::write(&path, &code).unwrap();
        let record = extract_syntactic(&code, path.to_str().unwrap()).unwrap();
        let mut files = vec![record.into()];
        resolve_package_constants(&mut files);
        files.iter_mut().for_each(identify);
        resolve_message_edges(&mut files);
        std::fs::remove_dir_all(&dir).unwrap();
        let text = |of: &Option<String>| of.as_deref().unwrap_or("-").replace('"', "");
        let edges = files[0].raw_message_edges.iter().map(|edge| &edge.item);
        let mut found: Vec<_> = edges
            .map(|edge| format!("{} {}", text(&edge.queue), text(&edge.routing_key)))
            .collect();
        found.sort();
        found.dedup();
        found
    }

    /// The same without the loop that nothing calls.
    fn keys(code: &str) -> Vec<String> {
        let mut found = bound(code);
        found.retain(|binding| !binding.starts_with("q v1."));
        found
    }

    const MAP: &str = "map[string]handler{\"a\": f, \"b.#\": g}";

    #[test]
    fn keys_of_a_map_in_a_field() {
        for code in [
            format!("func main() {{ b := &broker{{}}; b.consume({MAP}) }}"),
            format!("func main() {{ all := {MAP}; b := new(broker); b.consume(all) }}"),
            format!("var all = {MAP}\nfunc main() {{ b := &broker{{}}; b.consume(all) }}"),
            format!("func main() {{ b := &broker{{handlers: {MAP}}}; b.subscribe(nil) }}"),
            format!("func New(all map[string]handler) *broker {{ return &broker{{handlers: all}} }}\nfunc main() {{ New({MAP}).subscribe(nil) }}"),
            "func main() { all := make(map[string]handler); all[\"a\"] = f; all[\"b.#\"] = g; b := &broker{}; b.consume(all) }".to_string(),
            "func (b *broker) on(key string, h handler) { b.handlers[key] = h }\nfunc main() { b := &broker{}; b.on(\"a\", f); b.on(\"b.#\", g) }".to_string(),
        ] {
            assert_eq!(keys(&code), ["q a", "q b.#"], "{code}");
        }
    }

    #[test]
    fn unknown_keys() {
        for code in [
            "",
            "func main() { b := &broker{}; b.consume(load()) }",
            "func main() { b := &broker{}; b.consume(map[string]handler{os.Getenv(\"A\"): f}) }",
            "type other struct { handlers map[string]handler }\nfunc main() { o := &other{handlers: map[string]handler{\"a\": f, \"b\": g}} }",
        ] {
            assert_eq!(keys(code), ["q b.handlers"], "{code}");
        }
        for change in ["delete(all, \"a\")", "clear(all)"] {
            let code = format!(
                "func main() {{ all := map[string]handler{{\"a\": f}}; {change}; b := &broker{{}}; b.consume(all) }}"
            );
            assert_eq!(keys(&code), ["q -"], "{change}");
        }
    }

    #[test]
    fn queue_and_keys_of_one_call_belong_together() {
        let code = "func main() { listen(nil, \"q1\", map[string]handler{\"a\": f}); listen(nil, \"q2\", map[string]handler{\"b\": f}) }";
        let found = bound(code);
        assert_eq!(found, ["q b.handlers", "q1 v1.a", "q2 v1.b"]);
    }

    #[test]
    fn many_callers() {
        let twice = |i| {
            format!(
                "func (b *broker) f{}(m map[string]handler) {{ b.f{i}(m); b.f{i}(m) }}\n",
                i + 1
            )
        };
        let chain: String = (0..30).map(twice).collect();
        let first = "func (b *broker) f0(m map[string]handler) { b.consume(m) }\n";
        let last = format!("func main() {{ b := &broker{{}}; b.f30({MAP}) }}");
        let calls = |i| format!("func g{i}() {{ b := &broker{{}}; b.consume({MAP}) }}\n");
        let calls = |count| (0..count).map(calls).collect::<String>();
        let start = std::time::Instant::now();
        assert_eq!(keys(&format!("{first}{chain}{last}")), ["q b.handlers"]);
        // Too many to follow.
        assert_eq!(keys(&calls(1000)), ["q b.handlers"]);
        assert_eq!(keys(&calls(5)), ["q a", "q b.#"]);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
