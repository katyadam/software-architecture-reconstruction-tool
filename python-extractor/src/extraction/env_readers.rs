//! Environment readers of the libraries environs and django-environ: after `env = Env()`,
//! `env("X")` and `env.str("X")` read a variable as `os.getenv("X")` does.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use statix::{strings::unquote, util::named_operands};
use tree_sitter::Node;

const LIBRARIES: [&str; 2] = ["environs", "environ"];
/// Methods whose value is the text of the variable. `env(..)` is like `env.str(..)`.
const READERS: [&str; 4] = ["str", "int", "port", "get_value"];

/// `code` with `os.getenv(..)` for each such read, on the same lines. `None` if there is none.
pub(crate) fn with_plain_lookups(code: &str, root: Node) -> Option<String> {
    let mentions = ["environs", "import environ", "from environ "];
    if !mentions.iter().any(|text| code.contains(text)) {
        return None;
    }
    let names = Names::of(root, code);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for call in &names.calls {
        edits.extend(names.edits_of(*call, code).into_iter().flatten());
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut plain = code.to_string();
    for (range, text) in edits.iter().rev() {
        plain.replace_range(range.clone(), text);
    }
    (!edits.is_empty()).then_some(plain)
}

/// The names that a file binds, and its calls.
#[derive(Default)]
struct Names<'t, 'c> {
    /// `environs.Env`, as the file writes it.
    constructors: HashSet<String>,
    /// Scope and name -> whether each binding of it is a reader.
    bound: HashMap<(usize, &'c str), bool>,
    calls: Vec<Node<'t>>,
}

impl<'t, 'c> Names<'t, 'c> {
    fn of(root: Node<'t>, code: &'c str) -> Self {
        let mut names = Self::default();
        let mut pending = vec![root];
        let mut bindings = Vec::new();
        while let Some(node) = pending.pop() {
            pending.extend(named_operands(node));
            match node.kind() {
                "call" => names.calls.push(node),
                "import_statement" | "import_from_statement" => names.import(node, code),
                _ => bindings.extend(bound_by(node, code).into_iter().map(|name| (name, node))),
            }
        }
        for (name, node) in bindings {
            let is_reader = names.is_constructed(node, name, code);
            names.bind(name, &code[name.byte_range()], is_reader);
        }
        names
    }

    /// `from environs import env` gives a reader that is made already.
    fn import(&mut self, node: Node, code: &'c str) {
        let library = node.child_by_field_name("module_name");
        let library = library.map(|name| &code[name.byte_range()]);
        for name in node.children_by_field_name("name", &mut node.walk()) {
            let imported = name.child_by_field_name("name").unwrap_or(name);
            let imported = &code[imported.byte_range()];
            let bound = name.child_by_field_name("alias").unwrap_or(name);
            let bound = &code[bound.byte_range()];
            match library {
                None if LIBRARIES.contains(&imported) => {
                    self.constructors.insert(format!("{bound}.Env"));
                }
                Some(library) if LIBRARIES.contains(&library) && imported == "Env" => {
                    self.constructors.insert(bound.to_string());
                }
                _ => self.bind(
                    name,
                    bound,
                    library == Some("environs") && imported == "env",
                ),
            }
        }
    }

    fn bind(&mut self, at: Node, name: &'c str, is_reader: bool) {
        let scope = scope_of(at).id();
        let known = self.bound.entry((scope, name)).or_insert(is_reader);
        *known &= is_reader;
    }

    /// Is `binding` like `name = Env()`? A prefix for all names is not supported.
    fn is_constructed(&self, binding: Node, name: Node, code: &str) -> bool {
        let value = binding.child_by_field_name("right");
        let Some(call) = value.filter(|value| value.kind() == "call") else {
            return false;
        };
        let (function, arguments) = (
            call.child_by_field_name("function"),
            call.child_by_field_name("arguments"),
        );
        let has_prefix = arguments.is_some_and(|a| code[a.byte_range()].contains("prefix"));
        binding.kind() == "assignment"
            && binding.child_by_field_name("left") == Some(name)
            && function.is_some_and(|f| self.constructors.contains(&code[f.byte_range()]))
            && !has_prefix
    }

    /// Does `name` stand for a reader at `node`? The innermost scope that binds it decides.
    fn is_reader(&self, name: &str, node: Node) -> bool {
        let mut scope = scope_of(node);
        let mut is_first = true;
        loop {
            // The methods of a class do not see its variables.
            if (is_first || scope.kind() != "class_definition")
                && let Some(is_reader) = self.bound.get(&(scope.id(), name))
            {
                return *is_reader;
            }
            if scope.parent().is_none() {
                return false;
            }
            (scope, is_first) = (scope_of(scope), false);
        }
    }

    /// The changes that make `call`, if it reads a variable, one of `os.getenv`.
    fn edits_of(&self, call: Node, code: &str) -> Option<Vec<(Range<usize>, String)>> {
        let function = call.child_by_field_name("function")?;
        let object = self.reader_of(function, &READERS, code)?;
        let arguments = named_operands(call.child_by_field_name("arguments")?);
        let name = arguments.first()?;
        let variable = unquote(&code[name.byte_range()]).filter(|_| name.kind() == "string")?;
        let mut edits = vec![(function.byte_range(), "os.getenv".to_string())];
        let prefix = self.prefix_at(call, object, code)?;
        if !prefix.is_empty() {
            edits.push((name.byte_range(), format!("\"{prefix}{variable}\"")));
        }
        Some(edits)
    }

    /// `env` of `env` and of `env.method`, one of `methods`.
    fn reader_of<'n>(&self, function: Node, methods: &[&str], code: &'n str) -> Option<&'n str> {
        let object = match function.kind() {
            "attribute" => {
                let method = function.child_by_field_name("attribute")?;
                let is_known = methods.contains(&&code[method.byte_range()]);
                function
                    .child_by_field_name("object")
                    .filter(|_| is_known)?
            }
            _ if methods == READERS => function,
            _ => return None,
        };
        let name = &code[object.byte_range()];
        (object.kind() == "identifier" && self.is_reader(name, function)).then_some(name)
    }

    /// What the blocks `with env.prefixed("APP_"):` around `node` put before each name. `None`
    /// if that is no literal.
    fn prefix_at(&self, node: Node, reader: &str, code: &str) -> Option<String> {
        let mut prefix = String::new();
        let mut inner = node;
        while let Some(node) = inner.parent() {
            inner = node;
            if node.kind() != "with_statement" {
                continue;
            }
            let clause = node.named_child(0).map(named_operands).unwrap_or_default();
            for item in clause.into_iter().rev() {
                let Some(mut call) = item.child_by_field_name("value") else {
                    continue;
                };
                if call.kind() == "as_pattern" {
                    call = call.named_child(0)?;
                }
                let function = call.child_by_field_name("function");
                let is_prefix = function
                    .and_then(|function| self.reader_of(function, &["prefixed"], code))
                    .is_some_and(|object| object == reader);
                if is_prefix {
                    let arguments = named_operands(call.child_by_field_name("arguments")?);
                    prefix.insert_str(0, unquote(&code[arguments.first()?.byte_range()])?);
                }
            }
        }
        Some(prefix)
    }
}

/// The function, class or module around `node`, not itself. The name of a function is bound
/// outside of it, its parameters inside.
fn scope_of(node: Node) -> Node {
    let is_scope = |kind: &str| matches!(kind, "function_definition" | "class_definition");
    let named = node.parent().filter(|parent| {
        is_scope(parent.kind()) && parent.child_by_field_name("name") == Some(node)
    });
    let mut scope = named.unwrap_or(node);
    while let Some(parent) = scope.parent() {
        scope = parent;
        if is_scope(parent.kind()) || parent.kind() == "lambda" {
            break;
        }
    }
    scope
}

/// The names that `node` itself binds; imports are read elsewhere. `env.prefix = ..` makes another
/// reader of `env`.
fn bound_by<'t>(node: Node<'t>, code: &str) -> Vec<Node<'t>> {
    let target = match node.kind() {
        "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => "left",
        "named_expression" | "function_definition" | "class_definition" => "name",
        "as_pattern" => "alias",
        "parameters" | "lambda_parameters" | "global_statement" | "nonlocal_statement" => "",
        _ => return vec![],
    };
    let mut pending = match target {
        "" => named_operands(node),
        field => node.child_by_field_name(field).into_iter().collect(),
    };
    let mut names = Vec::new();
    while let Some(node) = pending.pop() {
        match node.kind() {
            "identifier" => names.push(node),
            "attribute" if code[node.byte_range()].ends_with(".prefix") => {
                pending.extend(node.child_by_field_name("object"));
            }
            "attribute" | "subscript" | "type" => {}
            "default_parameter" | "typed_default_parameter" => {
                pending.extend(node.child_by_field_name("name"));
            }
            _ => pending.extend(named_operands(node)),
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(code: &str) -> Option<String> {
        let tree = statix::util::get_python_tree(code);
        with_plain_lookups(code, tree.root_node())
    }

    /// The lines after the setup, once it is read.
    fn after(setup: &str, code: &str) -> String {
        let source = format!("{setup}\n{code}");
        let got = plain(&source).unwrap_or(source);
        got[setup.len() + 1..].to_string()
    }

    const ENV: &str = "from environs import Env\nenv = Env()";

    #[test]
    fn ways_to_make_a_reader() {
        for setup in [
            ENV,
            "import environs\nenv = environs.Env()",
            "import environs as e\nenv = e.Env(expand_vars=True)",
            "from environs import Env as E\nenv = E()",
            "from environs import env",
            "import environ\nenv = environ.Env(DEBUG=(bool, False))",
        ] {
            assert_eq!(after(setup, "env('X')"), "os.getenv('X')", "{setup}");
        }
        for setup in [
            "env = {}",
            "import environs\nenv = make()",
            "from own import Env\nenv = Env()",
            "from environs import Env\nenv = Env(prefix='A_')",
            "from environs import Env\nenv = Env()\nenv = other",
            "from environs import Env\nfor env in [Env()]: pass",
            "from os import environ\nenv = environ",
            "import environ\nenv = environ.Env()\nenv.prefix = 'A_'",
        ] {
            assert_eq!(after(setup, "env('X')"), "env('X')", "{setup}");
        }
    }

    #[test]
    fn reads() {
        for (code, want) in [
            ("env.str('X', 'd')", "os.getenv('X', 'd')"),
            (
                "env.str(\n  'X',\n  default='d')",
                "os.getenv(\n  'X',\n  default='d')",
            ),
            ("env.int('X', env('Y'))", "os.getenv('X', os.getenv('Y'))"),
            ("env.list('X')", "env.list('X')"),
            ("env.read_env()", "env.read_env()"),
            ("env(name)", "env(name)"),
            ("other.env('X')", "other.env('X')"),
            (
                "with env.prefixed('A_'), env.prefixed('B_'):\n  with env.prefixed('C_'):\n    env('X')",
                "with env.prefixed('A_'), env.prefixed('B_'):\n  with env.prefixed('C_'):\n    os.getenv(\"A_B_C_X\")",
            ),
            (
                "with env.prefixed('A_') as e:\n  env('X')",
                "with env.prefixed('A_') as e:\n  os.getenv(\"A_X\")",
            ),
            (
                "with env.prefixed(p):\n  env('X')",
                "with env.prefixed(p):\n  env('X')",
            ),
        ] {
            assert_eq!(after(ENV, code), want);
        }
    }

    #[test]
    fn innermost_scope_decides() {
        for unchanged in [
            "def f(env): env('X')",
            "def f(env=1): env('X')",
            "def f():\n  env = {}\n  env('X')",
            "g = lambda env: env('X')",
            "def f():\n  with open(p) as env: env('X')",
        ] {
            assert_eq!(after(ENV, unchanged), unchanged);
        }
        let inner = "def f():\n  env = Env()\n  env('X')\ndef g(): env('X')";
        assert_eq!(
            after("from environs import Env", inner),
            inner.replacen("env('X')", "os.getenv('X')", 1)
        );
        assert_eq!(
            after(ENV, "class C:\n  X = env('X')\n  def f(self): env('Y')"),
            "class C:\n  X = os.getenv('X')\n  def f(self): os.getenv('Y')"
        );
        let class = "class C:\n  env = Env()\n  X = env('X')\n  def f(self): env('X')";
        assert_eq!(
            after("from environs import Env", class),
            class.replacen("env('X')", "os.getenv('X')", 1)
        );
    }
}
