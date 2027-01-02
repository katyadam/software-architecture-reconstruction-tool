//! RabbitMQ bindings in a loop over a table, such as the keys of a map of handlers, that a caller
//! passes or a struct field keeps: one binding for each entry.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use models::{MessageEdge, MessageRole, placeholders::OPEN};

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
    /// The call in the loop, or what makes the struct.
    first: Place<'a>,
    /// The values of the fields of the struct: `b.queue`.
    given: BTreeMap<&'a str, Place<'a>>,
    /// The field with the table, and its value.
    table: Vec<Place<'a>>,
    callers: Vec<Place<'a>>,
}

impl<'a> Way<'a> {
    fn new(first: Place<'a>) -> Self {
        let (table, callers) = (Vec::new(), Vec::new());
        let given = BTreeMap::new();
        Self {
            first,
            given,
            table,
            callers,
        }
    }

    /// Which calls lead to the loop, without the chosen entry.
    fn calls(&self) -> Vec<usize> {
        let calls = self
            .callers
            .iter()
            .filter(|c| c.node.kind() == "call_expression");
        calls.chain([&self.first]).map(|c| c.node.id()).collect()
    }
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
    /// What the calls of `QueueBind` in loops of a file bind.
    pub(super) fn loops(&'a self, file: usize) -> Loops {
        let mut loops = Loops::new();
        let calls = self.records[file].call_statements.iter();
        for call in calls.filter(|call| call.metadata.function_name.ends_with(".QueueBind")) {
            let bound = self.source(file).and_then(|file| {
                let (root, (start, end)) = (file.tree.root_node(), at(call));
                let node = root.descendant_for_byte_range(start as usize, end as usize)?;
                self.bound(Place { node, file })
            });
            let arguments = call.metadata.arguments.iter().map(|a| a.value.clone());
            let hash = call.metadata.enclosing_function_hash.clone();
            let place = (hash.unwrap_or_default(), arguments.collect());
            let open = || BTreeSet::from([Bound::default()]);
            loops
                .entry(place)
                .or_default()
                .extend(bound.unwrap_or_else(open));
        }
        loops
    }

    /// What `call` binds with each entry, caller and struct. `None` if that is not known at all.
    fn bound(&'a self, call: Place<'a>) -> Option<BTreeSet<Bound>> {
        let arguments = call.arguments();
        let own: [Place; 3] = arguments.get(..3)?.try_into().ok()?;
        // The consumer finds its binding by the name of the field.
        let is_consumed = self.is_consumed(own[0]) == Some(true);
        let (mut found, mut dirs, mut runs) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        let mut pending = vec![Way::new(call)];
        let (mut is_loop, mut steps) = (false, 0..MAX_WAYS);
        while let Some(way) = pending.pop() {
            steps.next()?;
            let texts = own.map(|of| self.text_in(&way, of));
            let with = |callers| Way {
                callers,
                ..way.clone()
            };
            let end = outermost(way.first, &way.callers);
            let is_called =
                |text: &Result<_, _>| matches!(text, Err(Unknown::Caller | Unknown::Table));
            if let Err(Unknown::Field(field)) = texts[1] {
                pending.extend(self.structs(field, &own)?);
            } else if let Err(Unknown::Entry(table)) = texts[1] {
                is_loop = true;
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
                pending.extend(more.into_iter().map(with));
            } else {
                let known = |text: Result<String, _>| text.ok().filter(|t| !t.contains(OPEN));
                let [queue, key, exchange] = texts.map(known);
                found.insert([queue.filter(|_| !is_consumed), key, exchange]);
                dirs.insert(end.file.dir());
                runs.insert(way.calls());
            }
        }
        // Which queue belongs to which keys is not known.
        let is_mixed = |[queue, key, exchange]: &Bound| {
            key.is_some() && (exchange.is_none() || queue.is_none() && !is_consumed)
        };
        let is_unsure = runs.len() > 1 && found.iter().any(is_mixed);
        // Two programs can share this code, each with its own values.
        (is_loop && dirs.len() == 1 && !is_unsure).then_some(found)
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
        // A function that sets the field can replace the table of a struct that it makes.
        let is_replaced = makers.iter().any(|(setter, object, _)| {
            let range = setter.node.byte_range();
            let replaces = |(maker, other, _): &&(Place, Option<&str>, _)| {
                let (inner, is_same) = (maker.node.byte_range(), maker.node == setter.node);
                let is_inside = range.start <= inner.start && inner.end <= range.end;
                std::ptr::eq(maker.file, setter.file) && is_inside && (!is_same || other == object)
            };
            object.is_some() && makers.iter().filter(replaces).count() > 1
        });
        let ways = makers.into_iter().map(|(first, _, given)| Way {
            table: vec![table, given[table.text()]],
            given,
            ..Way::new(first)
        });
        (!is_replaced).then(|| ways.collect())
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
        let code = "func main() { listen(nil, \"q1\", map[string]handler{\"a\": f}); listen(nil, \"q2\", map[string]handler{\"b\": f}) }";
        let found = bound(code);
        assert_eq!(found, ["q b.handlers", "q1 v1.a", "q2 v1.b"]);
        let items = "type bind struct { q, k string }\nfunc main() { for _, b := range []bind{{\"q1\", \"a\"}, {\"q2\", \"b\"}} { ch.QueueBind(b.q, b.k, \"x\", false, nil) } }";
        assert_eq!(keys(items), ["q b.handlers", "q1 a", "q2 b"]);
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
