//! The Go files of a project, parsed when needed, with their packages and calls.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use models::ir::{language_rules::ProjectFiles, project::TypedFileRecord};
use models::{Callable, Namespace, Scope};
use tree_sitter::{Node, Tree};

use super::bindings::{Binding, binding, enclosing_declaration, names, spec};
use super::given_fields::{Read, Texts, given_parameters::Marked};
use super::types::Struct;
use crate::extraction::{
    imports::package_name,
    module_imports::Packages,
    parse_go_tree,
    shared::{node_text, operands, package_path, walk_named},
    uncalled_functions::Dead,
};

pub(in crate::extraction) struct Source<'a> {
    pub record: &'a TypedFileRecord,
    pub code: String,
    pub tree: Tree,
}

impl Source<'_> {
    /// Name of the import `module` in the file.
    pub(in crate::extraction) fn alias_of(&self, module: &str) -> Option<&str> {
        let mut imports = self.record.imports.iter();
        let import = imports.find(|i| i.orig_module == module)?;
        Some(import.codeword.as_str())
    }

    /// Path of the import that `alias` stands for.
    pub(in crate::extraction) fn module_of(&self, alias: &str) -> Option<&str> {
        let imports = self.record.imports.iter();
        let named = imports.filter(|i| i.codeword == alias || package_name(i) == alias);
        let import = named.min_by_key(|i| i.codeword != alias)?;
        Some(import.orig_module.as_str())
    }

    pub(in crate::extraction) fn dir(&self) -> String {
        package_path(&self.record.file_path)
    }
}

/// A node and the file it lies in.
#[derive(Clone, Copy)]
pub(in crate::extraction) struct Place<'a> {
    pub node: Node<'a>,
    pub file: &'a Source<'a>,
}

impl<'a> Place<'a> {
    pub(in crate::extraction) fn at(self, node: Node<'a>) -> Self {
        Self { node, ..self }
    }

    pub(in crate::extraction) fn field(self, name: &str) -> Option<Self> {
        self.node.child_by_field_name(name).map(|n| self.at(n))
    }

    pub(in crate::extraction) fn text(self) -> &'a str {
        node_text(self.node, &self.file.code)
    }

    /// Arguments of a call.
    pub(in crate::extraction) fn arguments(self) -> Vec<Self> {
        let list = self.field("arguments");
        let nodes = list.map(|l| operands(l.node)).unwrap_or_default();
        nodes.into_iter().map(|n| self.at(n)).collect()
    }
}

pub(in crate::extraction) struct Project<'a> {
    pub(in crate::extraction) records: &'a [&'a TypedFileRecord],
    packages: Packages<'a>,
    /// Did a search for a type meet a doubt, as with build tags? `None` if nobody asks.
    pub(super) is_unsure: Cell<Option<bool>>,
    read: &'a dyn Fn(&Path) -> Option<String>,
    sources: Vec<OnceCell<Option<Source<'a>>>>,
    /// Files of each package directory.
    dirs: HashMap<String, Vec<usize>>,
    /// Struct and field -> its text, if known.
    pub(in crate::extraction) field_texts: RefCell<HashMap<(Struct, String), Option<String>>>,
    /// Struct and the fields that a function reads -> their texts for each way to make it.
    pub(super) given: RefCell<HashMap<Read<'a>, BTreeSet<Texts>>>,
    /// Function, by node -> its calls.
    calls: RefCell<HashMap<usize, Vec<Place<'a>>>>,
    pub(in crate::extraction) dead: Dead,
    /// Function, by node -> its calls with marked parameters.
    pub(super) marked: RefCell<HashMap<usize, Marked<'a>>>,
    /// File -> where each name stands in it.
    named: RefCell<HashMap<usize, HashMap<&'a str, Vec<Place<'a>>>>>,
}

/// `c.load` for the name `load` in it, else the name itself.
fn with_operand(name: Node) -> Node {
    let is_field = |parent: &Node| parent.child_by_field_name("field") == Some(name);
    name.parent().filter(is_field).unwrap_or(name)
}

fn call_of(name: Place) -> Option<Place> {
    let callee = with_operand(name.node);
    let call = callee.parent().filter(|n| n.kind() == "call_expression")?;
    (call.child_by_field_name("function") == Some(callee)).then(|| name.at(call))
}

impl<'a> Project<'a> {
    /// `read` gives a file's text, also for `go.mod`.
    pub(in crate::extraction) fn new(
        records: &'a [&'a TypedFileRecord],
        paths: &'a ProjectFiles,
        read: &'a dyn Fn(&Path) -> Option<String>,
    ) -> Self {
        let mut dirs = HashMap::<_, Vec<_>>::new();
        for (at, record) in records.iter().enumerate() {
            let dir = dirs.entry(package_path(&record.file_path)).or_default();
            dir.push(at);
        }
        Self {
            records,
            packages: Packages::new(records, paths, read),
            is_unsure: Cell::default(),
            read,
            sources: records.iter().map(|_| OnceCell::new()).collect(),
            dirs,
            field_texts: RefCell::default(),
            given: RefCell::default(),
            calls: RefCell::default(),
            dead: Dead::new(),
            marked: RefCell::default(),
            named: RefCell::default(),
        }
    }

    pub(in crate::extraction) fn source(&self, at: usize) -> Option<&Source<'a>> {
        let source = self.sources[at].get_or_init(|| {
            let record = self.records[at];
            let code = (self.read)(Path::new(&record.file_path))?;
            let tree = parse_go_tree(&code).ok()?;
            Some(Source { record, code, tree })
        });
        source.as_ref()
    }

    /// Files of the package in `dir`, by index.
    pub(in crate::extraction) fn files_in(&self, dir: &str) -> &[usize] {
        self.dirs.get(dir).map_or(&[], Vec::as_slice)
    }

    /// Directory of the project package that `file` imports as `alias`.
    pub(in crate::extraction) fn imported_dir(
        &self,
        alias: &str,
        file: &TypedFileRecord,
    ) -> Option<String> {
        let import = file.imports.iter().find(|i| i.codeword == alias)?;
        let dir = self.packages.dir_of(&import.orig_module, &file.file_path)?;
        Some(dir.to_string_lossy().into_owned())
    }

    /// The declaration of the only package variable or constant `name` in `dir`.
    pub(in crate::extraction) fn package_variable(
        &'a self,
        dir: &str,
        name: &str,
    ) -> Option<Place<'a>> {
        let declares = |at: &&usize| {
            let mut keys = self.records[**at].assignments.keys();
            let types = &self.records[**at].declared_types.constants;
            keys.any(|key| key.scope == Scope::Global && key.variable_name == name)
                || types.get("").is_some_and(|names| names.contains_key(name))
        };
        let files = self.files_in(dir).iter().filter(declares);
        let mut specs = files.filter_map(|at| {
            let file = self.source(*at)?;
            let mut children = operands(file.tree.root_node()).into_iter();
            let node = children.find_map(|child| match child.kind() {
                "var_declaration" | "const_declaration" => spec(child, name, &file.code),
                _ => None,
            })?;
            Some(Place { node, file })
        });
        specs.next().filter(|_| specs.next().is_none())
    }

    /// The files that can use what the package in `dir` declares, by index.
    pub(in crate::extraction) fn files_seeing<'s>(
        &'s self,
        dir: &'s str,
    ) -> impl Iterator<Item = usize> + 's {
        // What only a test does, the program does not.
        let is_run = |at: &usize| !self.records[*at].file_path.ends_with("_test.go");
        (0..self.records.len()).filter(is_run).filter(move |at| {
            let mut imports = self.records[*at].imports.iter();
            self.files_in(dir).contains(at)
                || imports.any(|i| {
                    let imported = self.imported_dir(&i.codeword, self.records[*at]);
                    imported.as_deref() == Some(dir)
                })
        })
    }

    /// The calls of the function around `place`, in its package and in those that import it.
    pub(in crate::extraction) fn calls_around(&'a self, place: Place<'a>) -> Vec<Place<'a>> {
        let function = enclosing_declaration(place.node).map(|n| place.at(n));
        let Some((function, name)) = function.and_then(|f| Some((f, f.field("name")?.text())))
        else {
            return Vec::new();
        };
        if let Some(known) = self.calls.borrow().get(&function.node.id()) {
            return known.clone();
        }
        let calls = self.find_calls(function, name);
        let mut known = self.calls.borrow_mut();
        known.insert(function.node.id(), calls.clone());
        calls
    }

    fn find_calls(&'a self, function: Place<'a>, name: &str) -> Vec<Place<'a>> {
        let dir = function.file.dir();
        let files = self.files_seeing(&dir);
        let uses = files.filter_map(|at| self.uses(at, name)).flatten();
        let calls = uses.filter_map(call_of);
        calls.filter(|c| self.is_call_of(*c, function)).collect()
    }

    /// Where `name` stands in the code of a file, other than in texts and comments.
    fn uses(&'a self, at: usize, name: &str) -> Option<Vec<Place<'a>>> {
        let file = self.source(at).filter(|file| file.code.contains(name))?;
        let mut named = self.named.borrow_mut();
        let named = named.entry(at).or_insert_with(|| {
            let mut found = HashMap::new();
            walk_named(file.tree.root_node(), &mut |node| {
                if matches!(node.kind(), "identifier" | "field_identifier") {
                    let places: &mut Vec<_> = found.entry(node_text(node, &file.code)).or_default();
                    places.push(Place { node, file });
                }
            });
            found
        });
        named.get(name).cloned()
    }

    /// Whether the function around `place` can run in a way that `calls_around` does not find. A
    /// use too many only leaves a value unknown.
    pub(in crate::extraction) fn has_other_uses(&'a self, place: Place<'a>) -> Option<bool> {
        let function = place.at(enclosing_declaration(place.node)?);
        let (own, dir) = (function.field("name")?, place.file.dir());
        let name = own.text();
        let files = self.files_seeing(&dir);
        let uses = files.filter_map(|at| self.uses(at, name)).flatten();
        let is_known = |u: &_| call_of(*u).is_some_and(|c| self.is_call_of(c, function));
        let mut others = uses.filter(|u| u.node != own.node && !is_known(u));
        let is_method = function.field("receiver").is_some();
        // Code that does not import the package can call a method by an interface.
        let types = self.records.iter().map(|file| &file.declared_types);
        let mut members = types.flat_map(|types| types.members.values().flatten());
        let has_member = members.any(|member| member.split('(').next() == Some(name));
        let has_value = others.any(|u| self.is_value(u, is_method, &dir));
        if has_value || !is_method || has_member || !name.starts_with(char::is_uppercase) {
            return Some(has_value || is_method && has_member);
        }
        // A field of another type gives the method without an import, too.
        let is_run = |at: &usize| !self.records[*at].file_path.ends_with("_test.go");
        let files = (0..self.records.len()).filter(is_run);
        let calls = files.filter_map(|at| self.uses(at, name)).flatten();
        Some(calls.filter(is_known).count() > self.calls_around(place).len())
    }

    /// Can `name` stand for the method, or the function of the package in `dir`?
    fn is_value(&self, name: Place<'a>, is_method: bool, dir: &str) -> bool {
        let operand = name.at(with_operand(name.node)).field("operand");
        let (first, file) = (operand.unwrap_or(name), name.file);
        // A package can have another name than its directory.
        let is_own = match file.module_of(first.text()).filter(|_| operand.is_some()) {
            Some(_) => self.imported_dir(first.text(), file.record).as_deref() == Some(dir),
            None => operand.is_some() || file.dir() == dir,
        };
        let is_outer = matches!(binding(first.node, &file.code), Binding::Outer);
        let is_function = is_own && is_outer && first.node.kind() == "identifier";
        is_method && operand.is_some() || !is_method && is_function
    }

    fn is_call_of(&'a self, call: Place<'a>, function: Place<'a>) -> bool {
        let Some(callee) = call.field("function") else {
            return false;
        };
        if let Some(receiver) = function.field("receiver") {
            let declared = operands(receiver.node).first().copied();
            let datatype = declared.and_then(|d| d.child_by_field_name("type"));
            let own = datatype.and_then(|t| self.named_type(receiver.at(t).text(), function.file));
            let operand = callee.field("operand");
            return own.is_some() && operand.and_then(|o| self.type_of(o)) == own;
        }
        self.declaring_dir(callee).as_deref() == Some(function.file.dir().as_str())
    }

    /// Directory of the project package whose function `callee` names; none for a method.
    pub(in crate::extraction) fn declaring_dir(&self, callee: Place) -> Option<String> {
        match callee.node.kind() {
            // A closure in a variable hides the function.
            "identifier" => matches!(binding(callee.node, &callee.file.code), Binding::Outer)
                .then(|| callee.file.dir()),
            "selector_expression" => {
                let alias = callee.field("operand").filter(|o| self.is_import(*o))?;
                self.imported_dir(alias.text(), callee.file.record)
            }
            _ => None,
        }
    }

    /// The declaration of the project function that `callee` names.
    pub(in crate::extraction) fn function(&'a self, callee: Place<'a>) -> Option<Place<'a>> {
        let dir = self.declaring_dir(callee)?;
        let name = callee.field("field").unwrap_or(callee).text();
        let has = |at: &&usize| {
            let mut callables = self.records[**at].callables.iter();
            callables.any(|c| c.metadata.name == name)
        };
        let mut declarations = self.files_in(&dir).iter().filter(has).filter_map(|at| {
            let file = self.source(*at)?;
            let mut children = operands(file.tree.root_node()).into_iter();
            let node = children.find(|c| {
                let own = names(*c);
                c.kind() == "function_declaration"
                    && own.iter().any(|n| node_text(*n, &file.code) == name)
            })?;
            Some(Place { node, file })
        });
        let found = declarations.next();
        self.note_unsure(|| found.is_some() && declarations.next().is_some());
        found
    }

    pub(super) fn note_unsure(&self, is_doubt: impl FnOnce() -> bool) {
        if self.is_unsure.get() == Some(false) && is_doubt() {
            self.is_unsure.set(Some(true));
        }
    }

    /// The declaration of the project function or method that `call` runs.
    pub(in crate::extraction) fn called(&'a self, call: Place<'a>) -> Option<Place<'a>> {
        let callee = call.field("function")?;
        self.function(callee).or_else(|| {
            let name = callee.field("field")?.text();
            let (at, _) = self.method(&self.type_of(callee.field("operand")?)?, name)?;
            let file = self.source(at)?;
            let mut nodes = operands(file.tree.root_node()).into_iter();
            nodes.find_map(|node| {
                let own = Place { node, file };
                (own.field("name")?.text() == name && self.is_call_of(call, own)).then_some(own)
            })
        })
    }

    /// The method `name` of `holder`, and the index of its file.
    pub(in crate::extraction) fn method(
        &self,
        holder: &Struct,
        name: &str,
    ) -> Option<(usize, &'a Callable)> {
        let mut declarations = self.files_in(&holder.dir).iter().filter_map(|at| {
            let mut callables = self.records[*at].callables.iter().map(|c| &c.metadata);
            let is_own = |n: &Namespace| matches!(n, Namespace::Class(own) if *own == holder.name);
            let found = callables.find(|c| c.name == name && is_own(&c.namespace))?;
            Some((*at, found))
        });
        let (at, found) = declarations.next()?;
        self.note_unsure(|| declarations.any(|(_, m)| m.return_type != found.return_type));
        Some((at, found))
    }
}
