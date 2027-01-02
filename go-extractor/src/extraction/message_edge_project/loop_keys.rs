//! RabbitMQ bindings in a loop over a table that a struct field keeps, such as the keys of a map of
//! handlers: one binding for each entry.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use models::{MessageEdge, MessageRole, placeholders::OPEN};
use tree_sitter::Node;

use super::{FileSnapshot, open_keys::with_open_keys};
use crate::extraction::{
    at,
    project_types::project::{Place, Project},
    reverse_proxies::{MAX_WAYS, outermost, values::Unknown},
    shared::operands,
    source_form::source_form,
};

/// Queue, key and exchange of a binding, as far as they are known.
type Bound = [Option<String>; 3];

/// A way to run a loop.
#[derive(Clone)]
struct Way<'a> {
    /// What makes the struct.
    first: Place<'a>,
    /// The values of the fields of the struct: `b.queue`.
    given: BTreeMap<&'a str, Place<'a>>,
    /// The field with the table, and its value.
    table: Vec<Place<'a>>,
    callers: Vec<Place<'a>>,
}

/// By function and arguments of a `QueueBind`, what its loop binds. Without a key: something else.
pub(super) type Loops = HashMap<(String, Vec<String>), BTreeSet<Bound>>;

/// `edge` once for each entry of the table that its loop reads.
pub(super) fn with_keys(edge: &MessageEdge, file: &FileSnapshot) -> Vec<MessageEdge> {
    let arguments = edge.call_arguments.iter().map(|a| a.value.clone());
    let place = (edge.function_hash.clone(), arguments.collect());
    let Some(all) = (file.loops.get(&place)).filter(|_| edge.role == MessageRole::Binding) else {
        return with_open_keys(edge, file);
    };
    let text = |text: &Option<String>| text.as_ref().map(|text| source_form(text, true));
    let bound = all.iter().flat_map(|[queue, key, exchange]| match key {
        None => with_open_keys(edge, file),
        key => vec![MessageEdge {
            queue: text(queue).or(edge.queue.clone()),
            routing_key: text(key),
            exchange: text(exchange).or(edge.exchange.clone()),
            ..edge.clone()
        }],
    });
    bound.collect()
}

impl<'a> Project<'a> {
    /// What the calls of `QueueBind` in loops over fields of a file bind.
    pub(super) fn loops(&'a self, file: usize) -> Loops {
        let calls = self.records[file].call_statements.iter();
        let binds = calls.filter(|call| call.metadata.function_name.ends_with(".QueueBind"));
        let found = binds.filter_map(|call| {
            let (file, (start, end)) = (self.source(file)?, at(call));
            let root = file.tree.root_node();
            let node = root.descendant_for_byte_range(start as usize, end as usize)?;
            let bound = self.bound(Place { node, file })?;
            let arguments = call.metadata.arguments.iter().map(|a| a.value.clone());
            let hash = call.metadata.enclosing_function_hash.clone()?;
            Some(((hash, arguments.collect()), bound))
        });
        found.collect()
    }

    /// What `call` binds with each entry of the table in a field, for each struct. `None` if that is
    /// not known at all, or if there is no field: callers are resolved with the edges.
    fn bound(&'a self, call: Place<'a>) -> Option<BTreeSet<Bound>> {
        let arguments = call.arguments();
        let own: [Place; 3] = arguments.get(..3)?.try_into().ok()?;
        // The consumer finds its binding by the name of the field.
        let is_consumed = self.is_consumed(own[0]) == Some(true);
        let (mut found, mut dirs) = (BTreeSet::new(), BTreeSet::new());
        let Err(Unknown::Field(table)) = self.text(own[1], &[]) else {
            return None;
        };
        let is_known = !is_chosen(call, own[1]) && !self.is_changed(table);
        let mut pending = is_known.then(|| self.structs(table, &own))??;
        let (mut runs, mut steps) = (pending.len(), 0..MAX_WAYS);
        while let Some(way) = pending.pop() {
            steps.next()?;
            let texts = own.map(|of| self.text_in(&way, of));
            let with = |callers| Way {
                callers,
                ..way.clone()
            };
            let end = outermost(way.first, &way.callers);
            if let Err(Unknown::Entry(table)) = texts[1] {
                let entries = operands(table.node)
                    .into_iter()
                    .map(|entry| table.at(entry));
                pending.extend(entries.map(|e| with([&way.callers[..], &[e]].concat())));
            } else if texts.iter().any(is_called) {
                let more = self.with_callers(way.first, &way.callers);
                let is_lost = more.is_empty() && !way.callers.is_empty();
                if is_lost || self.has_other_uses(end) == Some(true) {
                    found.insert(Bound::default());
                }
                runs += more.len().saturating_sub(1);
                pending.extend(more.into_iter().map(with));
            } else {
                let known = |text: Result<String, _>| text.ok().filter(|t| !t.contains(OPEN));
                let [queue, key, exchange] = texts.map(known);
                found.insert([queue.filter(|_| !is_consumed), key, exchange]);
                dirs.insert(end.file.dir());
            }
        }
        // Which queue belongs to which keys is not known.
        let is_mixed = |[queue, key, exchange]: &Bound| {
            key.is_some() && (exchange.is_none() || queue.is_none() && !is_consumed)
        };
        let is_unsure = runs > 1 && found.iter().any(is_mixed);
        // Two programs can share this code, each with its own values.
        (dirs.len() == 1 && !is_unsure).then_some(found)
    }

    fn text_in(&'a self, way: &Way<'a>, of: Place<'a>) -> Result<String, Unknown<'a>> {
        match way.given.get(of.text()) {
            Some(value) => self.text(*value, &way.callers),
            None => self.text(of, &[&way.table[..], &way.callers].concat()),
        }
    }

    /// What makes each struct with a `table`, and the values of its fields in `own`.
    fn structs(&'a self, table: Place<'a>, own: &[Place<'a>; 3]) -> Option<Vec<Way<'a>>> {
        let object = table.field("operand")?;
        let fields = own.iter().chain([&table]).filter_map(|of| {
            let is_own = of.field("operand")?.text() == object.text();
            is_own.then_some((of.text(), of.field("field")?.text()))
        });
        let mut makers = self.makers(&(self.type_of(object)?, fields.collect()));
        makers.retain(|(.., given)| given.contains_key(table.text()));
        // With several, each has to set all that the loop reads, and none can replace another one.
        let prefix = format!("{}.", object.text());
        let is_sure = |(_, setter, given): &(Place, Option<&str>, BTreeMap<&str, Place>)| {
            let mut read = own.iter().map(|of| of.text());
            setter.is_none() && read.all(|of| given.contains_key(of) || !of.contains(&prefix))
        };
        if makers.len() > 1 && !makers.iter().all(is_sure) {
            return None;
        }
        let ways = makers.into_iter().map(|(first, _, given)| Way {
            table: vec![table, given[table.text()]],
            given,
            first,
            callers: Vec::new(),
        });
        Some(ways.collect())
    }

    /// Whether code sets or deletes entries of `table`, a field, or deletes some of a variable, which
    /// can be the same map.
    fn is_changed(&'a self, table: Place<'a>) -> bool {
        let name = table.field("field").map_or("", Place::text);
        let (entry, field) = (format!(".{name}["), format!(".{name}"));
        let changes = |line: &str| {
            let deleted = ["delete(", "clear("]
                .iter()
                .find_map(|f| line.split_once(f));
            let map = deleted.and_then(|(_, rest)| rest.split([',', ')']).next());
            map.is_some_and(|map| !map.contains('.') || map.ends_with(&field))
                || line.contains(&entry) && line.contains("] = ")
        };
        let dir = table.file.dir();
        let mut files = self.files_seeing(&dir).filter_map(|at| self.source(at));
        files.any(|file| file.code.lines().any(changes))
    }

    /// Whether a method of the same type reads messages of `queue`, a field: `b.queue`.
    fn is_consumed(&'a self, queue: Place<'a>) -> Option<bool> {
        let class = Some(self.type_of(queue.field("operand")?)?.name);
        let files = self.files_in(&queue.file.dir()).iter();
        let mut calls = files.flat_map(|at| &self.records[*at].call_statements);
        Some(calls.any(|call| {
            let is_consumer = call.metadata.function_name.contains(".Consume");
            let is_own = call.metadata.enclosing_class_name == class;
            is_own && is_consumer && call.raw_arguments.iter().any(|a| a == queue.text())
        }))
    }
}

fn is_called(text: &Result<String, Unknown>) -> bool {
    matches!(text, Err(Unknown::Caller | Unknown::Table))
}

/// Whether the loop around `call` skips entries or changes `key` in a way that texts do not show.
fn is_chosen(call: Place, key: Place) -> bool {
    let mut around = std::iter::successors(Some(call.node), Node::parent);
    let start = around
        .find(|n| n.kind() == "for_statement")
        .map(|n| n.start_byte());
    let before = &call.file.code[start.unwrap_or(0)..call.node.start_byte()];
    // `if err := ch.QueueBind(..)` is no condition.
    let before = before.rsplit_once('\n').map_or(before, |(lines, _)| lines);
    let is_in = |word: &&str| before.contains(*word) || key.text().contains(*word);
    ["if ", "switch ", "case ", "strings.", "Sprintf("]
        .iter()
        .any(is_in)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use super::super::resolve_message_edges;
    use crate::extraction::{extract_syntactic, identify, resolve_package_constants};

    const BROKER: &str = "type broker struct {\n\tqueue string\n\thandlers map[string]handler\n}\n
func (b *broker) subscribe(ch *amqp.Channel) { for key := range b.handlers { ch.QueueBind(\"q\", key, \"x\", false, nil) } }
func (b *broker) listen(ch *amqp.Channel) { for key := range b.handlers { ch.QueueBind(b.queue, \"v1.\" + key, \"x\", false, nil) } }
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

    /// Those of the queue `q`, with a method that sets the map.
    fn keys(code: &str) -> Vec<String> {
        let setter = "func (b *broker) consume(handlers map[string]handler) { b.handlers = handlers; b.subscribe(nil) }";
        let setter = if code.contains(".consume(") {
            setter
        } else {
            ""
        };
        let mut found = bound(&format!("{setter}\n{code}"));
        found.retain(|binding| binding.starts_with("q ") && !binding.contains(" v1."));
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
            format!(
                "func New(all map[string]handler) *broker {{ return &broker{{handlers: all}} }}\nfunc main() {{ New({MAP}).subscribe(nil) }}"
            ),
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
        for change in ["delete(all, \"a\")", "clear(all)", "all[\"c\"] = f"] {
            let code = format!(
                "func main() {{\n\tall := {MAP}\n\t{change}\n\tb := &broker{{}}\n\tb.consume(all)\n}}"
            );
            assert_eq!(keys(&code), ["q b.handlers"], "{change}");
        }
    }

    #[test]
    fn queue_and_keys_of_one_call_belong_together() {
        let code = "func main() { one := &broker{queue: \"q1\", handlers: map[string]handler{\"a\": f}}; two := &broker{queue: \"q2\", handlers: map[string]handler{\"b\": f}} }";
        let mut found = bound(code);
        found.retain(|binding| !binding.starts_with("q "));
        assert_eq!(found, ["q1 v1.a", "q2 v1.b"]);
        let items = "type bind struct { q, k string }\nfunc main() { for _, b := range []bind{{\"q1\", \"a\"}, {\"q2\", \"b\"}} { ch.QueueBind(b.q, b.k, \"x\", false, nil) } }";
        let found = bound(items);
        assert!(found.contains(&"q1 a".to_string()) && !found.contains(&"q1 b".to_string()));
    }

    #[test]
    fn a_replaced_map() {
        let code = format!(
            "func main() {{ b := &broker{{handlers: {MAP}}}; b.handlers = map[string]handler{{\"c\": f}}; b.subscribe(nil) }}"
        );
        assert_eq!(keys(&code), ["q c"]);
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
        assert_eq!(keys(&calls(2000)), ["q b.handlers"]);
        assert_eq!(keys(&calls(100)), ["q a", "q b.#"]);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
