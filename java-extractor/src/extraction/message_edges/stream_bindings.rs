//! Which functional beans Spring Cloud Stream binds, and to which destinations.
//!
//! The function `f` has the bindings `f-in-0`, `f-in-1`, .. and `f-out-0`, ..; the composed one
//! `f|g` has `fg-in-0` and `fg-out-0`. The destination of a binding without a configured one is
//! its own name.

use std::collections::{BTreeMap, HashSet};

use models::{
    DestinationField, MessageEdge, MessageRole, UnresolvedField,
    ir::{project::Sited, syntax::FileRecord},
    placeholders::{OPEN, Properties, PropertyScopes, expand_known},
};

use super::stream_functions::{BRIDGE_MARK, is_unbound};

const PACKAGE: &str = "org.springframework.cloud.stream";
const PREFIX: &str = "spring.cloud.stream.";
const BINDINGS: &str = "spring.cloud.stream.bindings.";
const DESTINATION: &str = ".destination";
/// Directory of tests; what is above the project says nothing.
pub(crate) const TESTS: &str = "/src/test/";
/// Other names for the bindings of functions.
const RENAMED: &str = "spring.cloud.stream.function.bindings.";
const DEFINITIONS: &[&str] = &[
    "spring.cloud.stream.function.definition",
    "spring.cloud.function.definition",
];

const IN: &str = "-in-";
const OUT: &str = "-out-";
const SIDES: [(MessageRole, &str); 2] = [(MessageRole::Consumer, IN), (MessageRole::Producer, OUT)];

/// An edge of a bean, with the index of its file.
type Bean = (usize, Sited<MessageEdge>);

/// What the files with one property scope have.
struct Module<'a> {
    properties: &'a Properties,
    uses_stream: bool,
    beans: BTreeMap<String, Vec<Bean>>,
    /// The sources of the bindings that `StreamBridge` calls name.
    bridged: HashSet<String>,
}

/// A function that is bound, as part of the composition `name` or alone.
struct Function<'a> {
    name: String,
    first: &'a str,
    last: &'a str,
}

/// Gives the functional beans in `records` the destinations of their bindings, and removes those
/// that are not bound. An edge that only the configuration tells is removed if a bean or a call
/// stands for it.
pub fn bind(records: &mut [FileRecord], scopes: &PropertyScopes) {
    let modules = modules(records, scopes);
    for module in modules.iter().filter(|m| m.uses_stream) {
        for function in module.functions() {
            for (at, edge) in module.edges(&function) {
                records[at].raw_message_edges.push(edge);
            }
        }
    }
    for record in records.iter_mut().filter(|r| !is_source(r)) {
        let scope = scopes.scope(&record.file_path);
        let module = modules
            .iter()
            .find(|m| scope.is_some_and(|scope| std::ptr::eq(scope, m.properties)));
        if let Some(module) = module {
            record
                .raw_message_edges
                .retain(|edge| !module.has_source_of(edge));
        }
    }
}

/// Turns the topic of a `StreamBridge` call from its binding into the placeholder of the
/// destination, which is the name of the binding by default.
pub fn bridge(edge: &mut MessageEdge) {
    // Pass 3 takes the quotes off.
    if edge.handler.as_deref() != Some(BRIDGE_MARK.trim_matches('"')) {
        return;
    }
    edge.handler = None;
    let topic = DestinationField::Topic;
    let binding = edge.topic.clone().unwrap_or_default();
    let is_open = binding.starts_with(OPEN);
    if edge.unresolved(topic).is_some() && !is_open {
        // The same source or constant can name another destination in each service.
        let mark = UnresolvedField {
            field: topic,
            definition: None,
            guess: false,
            known_part: None,
        };
        edge.mark(topic, Some(mark));
    } else if is_open || !binding.contains(':') {
        // A name with a colon is no key of a property.
        edge.destination = format!("{OPEN}{BINDINGS}{binding}{DESTINATION}:{binding}}}");
        edge.topic = Some(edge.destination.clone());
    }
}

fn is_bridged(edge: &MessageEdge) -> bool {
    edge.handler.as_deref() == Some(BRIDGE_MARK)
}

/// Takes the unbound edges out of `records`. Test code binds nothing.
fn modules<'a>(records: &mut [FileRecord], scopes: &'a PropertyScopes) -> Vec<Module<'a>> {
    let mut modules: Vec<Module> = Vec::new();
    for (at, record) in records.iter_mut().enumerate() {
        let edges = &mut record.raw_message_edges;
        let beans: Vec<_> = edges.extract_if(.., |edge| is_unbound(edge)).collect();
        let mut imports = record.imports.iter();
        let uses_stream = imports.any(|i| i.orig_module.starts_with(PACKAGE));
        if beans.is_empty() && !uses_stream || record.file_path.contains(TESTS) {
            continue;
        }
        let Some(properties) = scopes.scope(&record.file_path) else {
            continue;
        };
        let known = modules
            .iter()
            .position(|m| std::ptr::eq(m.properties, properties));
        let known = known.unwrap_or_else(|| {
            modules.push(Module {
                properties,
                uses_stream: properties.keys().any(|key| key.starts_with(PREFIX)),
                beans: BTreeMap::new(),
                bridged: HashSet::new(),
            });
            modules.len() - 1
        });
        let module = &mut modules[known];
        module.uses_stream |= uses_stream;
        let bridged = record.raw_message_edges.iter().filter(|e| is_bridged(e));
        module
            .bridged
            .extend(bridged.filter_map(|e| e.topic.clone()));
        for edge in beans {
            let bean = module.beans.entry(edge.destination.clone()).or_default();
            bean.push((at, edge));
        }
    }
    modules
}

fn is_source(record: &FileRecord) -> bool {
    record.file_path.ends_with(".java")
}

impl Module<'_> {
    /// Those that the configuration defines. Without a definition Spring binds an only function;
    /// one with a configured binding is meant to be bound too.
    fn functions(&self) -> Vec<Function<'_>> {
        let mut definitions = DEFINITIONS
            .iter()
            .filter_map(|key| self.properties.get(*key));
        let definition = definitions.find(|d| !d.trim().is_empty());
        let definition = definition.map(|d| expand_known(d, Some(self.properties)));
        // One that the environment gives is not known.
        if let Some(definition) = definition.filter(|d| !d.contains(OPEN)) {
            let known = |name: &str| self.beans.get_key_value(name).map_or("", |(k, _)| k);
            let function = |composed: &str| {
                let parts: Vec<&str> = composed.split([',', '|']).map(str::trim).collect();
                Function {
                    name: parts.concat(),
                    first: known(parts[0]),
                    last: known(parts[parts.len() - 1]),
                }
            };
            return definition.split(';').map(function).collect();
        }
        let names = self.beans.keys();
        names
            .filter(|bean| self.beans.len() == 1 || self.is_configured(bean))
            .map(|bean| Function {
                name: bean.clone(),
                first: bean,
                last: bean,
            })
            .collect()
    }

    fn is_configured(&self, bean: &str) -> bool {
        let mut bindings = self.properties.keys().filter_map(|k| {
            let binding = k.strip_prefix(BINDINGS).or(k.strip_prefix(RENAMED))?;
            binding.strip_prefix(bean)
        });
        bindings.any(|rest| [IN, OUT].iter().any(|s| rest.starts_with(s)))
            || self.configured(bean).is_some() && !self.is_bridged(bean)
    }

    fn edges(&self, function: &Function) -> Vec<Bean> {
        let mut edges = Vec::new();
        for (role, side) in SIDES {
            for (at, edge) in self.end(function, role) {
                for topic in self.destinations(function, side) {
                    let mut edge = edge.clone();
                    // A configured value, not a name: source form of a literal.
                    edge.item.topic = Some(format!("\"{topic}\""));
                    edge.item.destination = topic;
                    edges.push((*at, edge));
                }
            }
        }
        edges
    }

    /// The edges of the bean at the end of `function` that has this role.
    fn end(&self, function: &Function, role: MessageRole) -> impl Iterator<Item = &Bean> {
        let bean = match role {
            MessageRole::Consumer => function.first,
            _ => function.last,
        };
        let edges = self.beans.get(bean).into_iter().flatten();
        edges.filter(move |(_, edge)| edge.role == role)
    }

    /// The bindings of `function` on one side, by index.
    fn bindings(&self, function: &Function, side: &str) -> BTreeMap<usize, String> {
        let own = format!("{}{side}", function.name);
        let index = |key: &String| {
            let binding = key.strip_prefix(BINDINGS).or(key.strip_prefix(RENAMED))?;
            let index = binding.strip_prefix(&own)?.split('.').next()?;
            index.parse::<usize>().ok()
        };
        let configured = self.properties.keys().filter_map(index);
        let named = |index| {
            let binding = format!("{own}{index}");
            let renamed = self.properties.get(&format!("{RENAMED}{binding}"));
            let renamed = renamed.map(|name| expand_known(name, Some(self.properties)));
            (index, renamed.unwrap_or(binding))
        };
        configured.chain([0]).map(named).collect()
    }

    /// The destinations of `function` on one side, in the order of the bindings.
    fn destinations(&self, function: &Function, side: &str) -> Vec<String> {
        let mut found = Vec::new();
        for (index, binding) in self.bindings(function, side) {
            let destination = self
                .configured(&binding)
                .or_else(|| self.named_like(function).filter(|_| index == 0))
                .unwrap_or(&binding);
            let destination = expand_known(destination, Some(self.properties));
            match side {
                // An input can read several.
                IN => found.extend(destination.split(',').map(|d| d.trim().to_string())),
                _ => found.push(destination),
            }
        }
        found.retain(|destination| !destination.is_empty());
        found
    }

    fn configured(&self, binding: &str) -> Option<&String> {
        let key = format!("{BINDINGS}{binding}{DESTINATION}");
        self.properties.get(&key)
    }

    /// The destination of a binding with just the name of the bean `function`, which has only one
    /// direction. Spring itself would use `f-in-0`; such a configuration, left from the
    /// annotation model, still tells what the bean is for.
    fn named_like(&self, function: &Function) -> Option<&String> {
        let bean = self.beans.get(function.name.as_str())?;
        let role = &bean.first()?.1.role;
        let has_one = bean.iter().all(|(_, edge)| edge.role == *role);
        let is_free = has_one && !self.is_bridged(&function.name);
        self.configured(&function.name).filter(|_| is_free)
    }

    /// Does a `StreamBridge` call name `binding`?
    fn is_bridged(&self, binding: &str) -> bool {
        self.bridged.contains(&format!("\"{binding}\""))
    }

    /// Does the source say more than `edge`, from a line of the configuration? Not if it has
    /// another destination, as in another profile, for a binding that is in use.
    fn has_source_of(&self, edge: &MessageEdge) -> bool {
        let Some(binding) = edge.handler.as_deref() else {
            return false;
        };
        let is_bound = |function: &Function| {
            SIDES.into_iter().any(|(role, side)| {
                let mut bindings = self.bindings(function, side).into_values();
                bindings.any(|b| b == binding) && self.end(function, role).next().is_some()
            })
        };
        if self.is_bridged(binding) || self.functions().iter().any(is_bound) {
            return self.configured(binding) == Some(&edge.destination);
        }
        let is_of = |bean: &String| {
            let rest = binding.strip_prefix(bean.as_str());
            rest.is_some_and(|rest| [IN, OUT].iter().any(|side| rest.starts_with(side)))
        };
        self.configured(binding).is_some() && self.beans.keys().any(is_of)
    }
}
