//! Fields that get their value from the environment: those of a pydantic `BaseSettings`, and
//! those that a method like `load` reads for the object it makes.

use std::collections::{BTreeMap, BTreeSet};

use models::ir::{
    ast::Expr,
    syntax::{DeclaredClass, EnvField},
};
use statix::{
    python::{
        env_lookup::env_lookup,
        parser::{KEYWORD, parse_expression},
    },
    strings::unquote,
    util::{named_operands, node_text_without_comments},
};
use tree_sitter::Node;

use super::settings::is_settings_base;

const CONSTRUCTOR: &str = "__init__";
const POST_INIT: &str = "__post_init__";
/// What gives a pydantic field other names, the one that counts first.
const ALIASES: [&str; 3] = ["validation_alias", "alias", "env"];

/// The fields that an object made by `source` reads from the environment. `name`: the class as
/// `source` writes it. A `source` that is no call of it, like that of a parameter, stands for
/// `Settings()`.
pub(crate) fn environment_fields(class: &DeclaredClass, name: &str, source: &str) -> Vec<EnvField> {
    let of = |method: &str| class.environment.get(method).cloned().unwrap_or_default();
    let is_name = |object: &Expr| matches!(object, Expr::Var(object) if object == name);
    match parse_expression(source) {
        Some(Expr::Call {
            name: function,
            args,
            ..
        }) if function == name => {
            // An argument wins over the environment. It can also have the name of an alias.
            let Some(passed) = args.iter().map(argument_name).collect::<Option<Vec<_>>>() else {
                return vec![];
            };
            let mut fields = of(CONSTRUCTOR);
            let is_passed = |name: &String| passed.contains(&name.as_str());
            fields.retain(|f| !is_passed(&f.name) && !f.variables.iter().any(is_passed));
            fields
        }
        Some(Expr::Call {
            name: method,
            receiver: Some(object),
            ..
        }) if is_name(&object) => {
            let mut fields = of(&method);
            if !fields.is_empty() {
                let mut others = of(CONSTRUCTOR);
                others.retain(|other| fields.iter().all(|field| field.name != other.name));
                fields.extend(others);
            }
            fields
        }
        _ => of(CONSTRUCTOR),
    }
}

/// `None` for `**values` and for the option that replaces the prefix.
fn argument_name(argument: &Expr) -> Option<&str> {
    match argument {
        Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
            let (name, _) = fields.first()?;
            (!name.is_empty() && name != "_env_prefix").then_some(name)
        }
        _ => None,
    }
}

/// By the method that makes the object.
pub(super) fn environment_of(class: Node, code: &str) -> BTreeMap<String, Vec<EnvField>> {
    let mut found = BTreeMap::new();
    let bases = class.child_by_field_name("superclasses");
    let mut bases = bases.map(named_operands).unwrap_or_default().into_iter();
    if bases.any(|base| is_settings_base(&code[base.byte_range()])) {
        let fields = settings_fields(class, code).unwrap_or_default();
        found.insert(CONSTRUCTOR.to_string(), fields);
    }
    let body = class.child_by_field_name("body");
    let members = body.map(named_operands).unwrap_or_default();
    let changes_arguments = |member: &Node| {
        let name = field_text(*member, "name", code);
        member.kind() == "function_definition" && matches!(name, Some(CONSTRUCTOR | POST_INIT))
    };
    if members.iter().any(changes_arguments) {
        return found;
    }
    for member in members {
        let is_on_class = named_operands(member)
            .iter()
            .any(|part| part.kind() == "decorator" && &code[part.byte_range()] == "@classmethod");
        let method = member.child_by_field_name("definition");
        if let Some(method) = method.filter(|_| is_on_class)
            && let Some(name) = field_text(method, "name", code)
            && let Some(fields) = made_fields(method, code)
            && fields.iter().any(|field| !field.variables.is_empty())
        {
            found.insert(name.to_string(), fields);
        }
    }
    found
}

/// The fields of a `BaseSettings`. `None` if the names of their variables are not known.
fn settings_fields(class: Node, code: &str) -> Option<Vec<EnvField>> {
    let prefix = env_prefix(class, code)?;
    let members = named_operands(class.child_by_field_name("body")?);
    let assignments = members.into_iter().filter_map(|member| {
        let assignment = member.named_child(0)?;
        (assignment.kind() == "assignment").then_some(assignment)
    });
    Some(
        assignments
            .filter_map(|assignment| settings_field(assignment, &prefix, code))
            .collect(),
    )
}

// ponytail: names are compared without case also under `case_sensitive=True`; read that option
// if a project has variables that differ only in case.
fn settings_field(assignment: Node, prefix: &str, code: &str) -> Option<EnvField> {
    let left = assignment.child_by_field_name("left")?;
    let name = &code[left.byte_range()];
    let datatype = field_text(assignment, "type", code).unwrap_or_default();
    let is_field = left.kind() == "identifier"
        && name != "model_config"
        && !name.starts_with('_')
        && !datatype.contains("ClassVar");
    let options = field_options(assignment, code);
    let alias = ALIASES
        .iter()
        .find_map(|alias| option(&options, alias, code));
    let variables = match alias {
        Some(alias) => strings_in(alias, code)?,
        None => vec![format!("{prefix}{name}")],
    };
    let value = assignment.child_by_field_name("right");
    let default = match value.filter(|value| is_field_call(*value, code)) {
        Some(_) => options
            .iter()
            .find(|argument| argument.kind() != "keyword_argument")
            .copied()
            .or_else(|| option(&options, "default", code)),
        None => value,
    };
    let default = default.filter(|default| default.kind() != "ellipsis");
    is_field.then(|| EnvField {
        name: name.to_string(),
        variables,
        default: default.map(|default| node_text_without_comments(default, code)),
    })
}

/// The arguments of the `Field(..)` in the value or in the type of `assignment`.
fn field_options<'t>(assignment: Node<'t>, code: &str) -> Vec<Node<'t>> {
    let mut pending: Vec<Node> = ["type", "right"]
        .iter()
        .filter_map(|part| assignment.child_by_field_name(part))
        .collect();
    while let Some(node) = pending.pop() {
        if is_field_call(node, code) {
            let arguments = node.child_by_field_name("arguments");
            return arguments.map(named_operands).unwrap_or_default();
        }
        pending.extend(named_operands(node));
    }
    vec![]
}

fn is_field_call(node: Node, code: &str) -> bool {
    let function = field_text(node, "function", code).unwrap_or_default();
    node.kind() == "call" && function.rsplit('.').next() == Some("Field")
}

fn option<'t>(options: &[Node<'t>], name: &str, code: &str) -> Option<Node<'t>> {
    let mut named = options.iter();
    named
        .find(|argument| field_text(**argument, "name", code) == Some(name))?
        .child_by_field_name("value")
}

/// `env_prefix` of `model_config`, of the inner class `Config` or of the class. `None` if it is
/// no literal.
fn env_prefix(class: Node, code: &str) -> Option<String> {
    let mut prefixes = Vec::new();
    let mut pending = vec![class];
    while let Some(node) = pending.pop() {
        let (name, value) = match node.kind() {
            "function_definition" => continue,
            // Another class, which has its own.
            "class_definition"
                if node != class && field_text(node, "name", code) != Some("Config") =>
            {
                continue;
            }
            "keyword_argument" => ("name", "value"),
            "pair" => ("key", "value"),
            "assignment" => ("left", "right"),
            _ => ("", ""),
        };
        let name = field_text(node, name, code).map(|name| unquote(name).unwrap_or(name));
        match (name, node.child_by_field_name(value)) {
            (Some("env_prefix"), Some(value)) => prefixes.push(unquote(&code[value.byte_range()])?),
            // Shared options that are not read here.
            (Some("model_config"), Some(value))
                if !matches!(value.kind(), "call" | "dictionary")
                    || code[value.byte_range()].contains("**") =>
            {
                return None;
            }
            _ => {}
        }
        pending.extend(named_operands(node));
    }
    match prefixes[..] {
        [] => Some(String::new()),
        [prefix] => Some(prefix.to_string()),
        _ => None,
    }
}

/// The names in `"X"`, `["X", "Y"]` and `AliasChoices("X", "Y")`. `None` if one is no literal.
fn strings_in(node: Node, code: &str) -> Option<Vec<String>> {
    let parts = match node.kind() {
        "string" => return Some(vec![unquote(&code[node.byte_range()])?.to_string()]),
        "call" if field_text(node, "function", code)?.ends_with("AliasChoices") => {
            named_operands(node.child_by_field_name("arguments")?)
        }
        "list" | "tuple" => named_operands(node),
        _ => return None,
    };
    let names = parts.into_iter().map(|part| strings_in(part, code));
    Some(names.collect::<Option<Vec<_>>>()?.concat())
}

/// The fields that a class method gives to the only object it returns, `cls(x=.., **values)`.
fn made_fields(method: Node, code: &str) -> Option<Vec<EnvField>> {
    let body = method.child_by_field_name("body")?;
    let class = field_text(method, "parameters", code)?;
    let class = class.trim_matches(['(', ')']).split([',', ':']).next()?;
    let mut returned = Vec::new();
    let mut pending = vec![body];
    while let Some(node) = pending.pop() {
        match node.kind() {
            "function_definition" | "lambda" => {}
            "return_statement" => returned.push(node),
            _ => pending.extend(named_operands(node)),
        }
    }
    let [returned] = returned[..] else {
        return None;
    };
    let call = returned.named_child(0)?;
    if call.kind() != "call" || field_text(call, "function", code) != Some(class.trim()) {
        return None;
    }
    let mut fields = Vec::new();
    for argument in named_operands(call.child_by_field_name("arguments")?) {
        match argument.kind() {
            "keyword_argument" => {
                let name = field_text(argument, "name", code)?;
                fields.push(made_field(
                    name,
                    argument.child_by_field_name("value")?,
                    code,
                ));
            }
            "dictionary_splat" => {
                let values = argument.named_child(0)?;
                fields.extend(fields_in(dictionary(values, body, code)?, code)?);
            }
            _ => return None,
        }
    }
    let names: BTreeSet<_> = fields.iter().map(|field| &field.name).collect();
    (names.len() == fields.len()).then_some(fields)
}

/// `values` itself, or the dictionary that the variable stands for, if nothing else in `body`
/// mentions it.
fn dictionary<'t>(values: Node<'t>, body: Node<'t>, code: &str) -> Option<Node<'t>> {
    if values.kind() != "identifier" {
        return (values.kind() == "dictionary").then_some(values);
    }
    let name = &code[values.byte_range()];
    let mut mentions = Vec::new();
    let mut pending = vec![body];
    while let Some(node) = pending.pop() {
        if node.kind() == "identifier" && &code[node.byte_range()] == name {
            mentions.push(node);
        }
        pending.extend(named_operands(node));
    }
    mentions.retain(|mention| *mention != values);
    let [target] = mentions[..] else {
        return None;
    };
    let assignment = target.parent()?;
    // Not one in an `if`.
    let is_plain = assignment.kind() == "assignment"
        && assignment.child_by_field_name("left") == Some(target)
        && assignment.parent()?.parent() == Some(body);
    let value = assignment.child_by_field_name("right")?;
    (is_plain && value.kind() == "dictionary").then_some(value)
}

/// `None` if a key is not known.
fn fields_in(dictionary: Node, code: &str) -> Option<Vec<EnvField>> {
    let mut fields = Vec::new();
    for pair in named_operands(dictionary) {
        let key = unquote(field_text(pair, "key", code)?)?;
        fields.push(made_field(key, pair.child_by_field_name("value")?, code));
    }
    Some(fields)
}

/// Without variables and default if `value` is neither a lookup nor a text.
fn made_field(name: &str, value: Node, code: &str) -> EnvField {
    let (variables, default) = match env_lookup(value, code) {
        Some(lookup) => (vec![lookup.name], lookup.default),
        None => {
            let text = unquote(&code[value.byte_range()]);
            (vec![], text.map(str::to_string))
        }
    };
    EnvField {
        name: name.to_string(),
        variables,
        default: default.filter(|default| !default.is_empty()),
    }
}

fn field_text<'c>(node: Node, name: &str, code: &'c str) -> Option<&'c str> {
    let field = node.child_by_field_name(name)?;
    Some(&code[field.byte_range()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::entities::classes::declared_types;

    /// `field=variables=default` of the object that `source` makes of the class `C`.
    fn read(code: &str, source: &str) -> Vec<String> {
        let tree = statix::util::get_python_tree(code);
        let types = declared_types(tree.root_node(), code);
        let fields = environment_fields(&types.classes["C"], "C", source).into_iter();
        let default = |field: &EnvField| field.default.clone().unwrap_or_default();
        fields
            .map(|f| format!("{}={}={}", f.name, f.variables.join(","), default(&f)))
            .collect()
    }

    fn settings(body: &str) -> Vec<String> {
        read(&format!("class C(BaseSettings):\n  {body}\n"), "C()")
    }

    #[test]
    fn variables_and_defaults_of_settings() {
        for (body, want) in [
            ("x: str", "x=x="),
            ("x: str = 'd'  # why", "x=x='d'"),
            ("x: str = Field(...)", "x=x="),
            ("x: str = Field('d', env='Y')", "x=Y='d'"),
            ("x: str = Field(alias='Z', validation_alias='Y')", "x=Y="),
            ("x: str = Field(default='d', env=['Y', 'Z'])", "x=Y,Z='d'"),
            (
                "x: str = Field(validation_alias=AliasChoices('Y', 'Z'))",
                "x=Y,Z=",
            ),
            ("x: Annotated[str, Field(alias='Y')] = 'd'", "x=Y='d'"),
            ("env: str = 'dev'", "env=env='dev'"),
            (
                "model_config = SettingsConfigDict(env_prefix='P_')\n  x: str",
                "x=P_x=",
            ),
            (
                "x: str\n  class D(BaseSettings):\n    model_config = {'env_prefix': 'D_'}",
                "x=x=",
            ),
            (
                "model_config = {'env_prefix': 'P_'}\n  x: str = Field(alias='Y')",
                "x=Y=",
            ),
            ("x: str\n  class Config:\n    env_prefix = 'P_'", "x=P_x="),
        ] {
            assert_eq!(settings(body), [want], "{body}");
        }
        for body in [
            "x: str = Field(alias=NAME)",
            "x: ClassVar[str] = 'd'",
            "_x: str = 'd'",
            "model_config = SettingsConfigDict(env_prefix=PREFIX)\n  x: str",
            "model_config = SHARED\n  x: str",
            "model_config = SettingsConfigDict(**SHARED)\n  x: str",
        ] {
            assert!(settings(body).is_empty(), "{body}");
        }
    }

    #[test]
    fn arguments_win_over_the_environment() {
        let code = "class C(pydantic.BaseSettings):\n  x: str\n  y: str\n";
        for (source, want) in [
            ("C()", &["x=x=", "y=y="][..]),
            ("C(_env_file='.env')", &["x=x=", "y=y="]),
            ("C(x='a')", &["y=y="]),
            ("C(**values)", &[]),
            ("C(_env_prefix='P_')", &[]),
            ("conf.C(x='a')", &["y=y="]),
            // The value of a parameter.
            ("", &["x=x=", "y=y="]),
        ] {
            assert_eq!(read(code, source), want, "{source}");
        }
        let alias = "class C(BaseSettings):\n  x: str = Field(alias='Y')\n";
        assert!(read(alias, "C(Y='a')").is_empty());
        let method = "class C(BaseSettings):\n  x: str\n  y: str\n  @classmethod\n  def load(cls):\n    return cls(x=os.getenv('Z'))\n";
        assert_eq!(read(method, "C.load()"), ["x=Z=", "y=y="]);
        assert!(read("class C(BaseModel):\n  x: str\n", "C()").is_empty());
        let twice = "class C(BaseSettings):\n  x: str\nclass C(BaseSettings):\n  y: str\n";
        assert!(read(twice, "C()").is_empty());
    }

    #[test]
    fn fields_of_an_object_that_a_class_method_makes() {
        let made = |body: &str| {
            let code = format!("class C:\n  @classmethod\n  def load(cls):\n    {body}\n");
            read(&code, "C.load()")
        };
        let want = ["x=X=", "y==d"];
        for body in [
            "return cls(x=os.environ['X'], y='d')",
            "values = {'x': os.getenv('X'), 'y': 'd'}\n    return cls(**values)",
            "return cls(**{'x': os.getenv('X')}, y='d')",
        ] {
            assert_eq!(made(body), want, "{body}");
        }
        // Not the default of the class.
        for unknown in ["f()", "f'{y}'", "''"] {
            let body = format!("return cls(x=os.getenv('X'), y={unknown})");
            assert_eq!(made(&body), ["x=X=", "y=="], "{body}");
        }
        for body in [
            "values = {'x': os.getenv('X')}\n    values['x'] = 'd'\n    return cls(**values)",
            "values = {'x': os.getenv('X')}\n    change(values)\n    return cls(**values)",
            "if a:\n      values = {'x': os.getenv('X')}\n    return cls(**values)",
            "values = {name: os.getenv('X')}\n    return cls(**values)",
            "if a:\n      return cls(x='d')\n    return cls(x=os.getenv('X'))",
            "return cls(x='d')",
            "return cls(x=os.getenv('X'))\n  def __post_init__(self): self.x += '/'",
            "return other(x=os.getenv('X'))",
            "return cls(os.getenv('X'))",
            "return cls(x=os.getenv('X'), **{'x': 'd'})",
        ] {
            assert!(made(body).is_empty(), "{body}");
        }
    }
}
