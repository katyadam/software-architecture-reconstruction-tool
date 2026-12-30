//! Text of the expression that gives a proxy target, with `${NAME}` for what the
//! environment sets.

use std::collections::BTreeSet;

use models::placeholders::OPEN;
use statix::strings::unquote;
use tree_sitter::Node;

use super::tables::{Value, is_entry};
use crate::extraction::literal_hosts::environment_name;
use crate::extraction::project_types::bindings::{
    Binding, assigned_hosts, binding, fields, is_given_away, value as value_of,
};
use crate::extraction::project_types::project::{Place, Project};
use crate::extraction::project_types::types::Struct;
use crate::extraction::shared::{apply_sprintf, is_addition, operands};

pub(in crate::extraction) enum Unknown<'a> {
    /// A parameter of the outermost function: its callers know.
    Caller,
    /// One of the entries of this table.
    Entry(Place<'a>),
    Value,
}

type Text<'a> = Result<String, Unknown<'a>>;

/// Library functions that return the text of their first argument, as far as the host goes.
const KEEPS_HOST: &[(&str, &str)] = &[
    ("net/url", "Parse"),
    ("net/url", "ParseRequestURI"),
    ("strings", "TrimRight"),
    ("strings", "TrimSpace"),
    ("strings", "TrimSuffix"),
];
/// Library functions that read the variable named by their first argument.
const READS_ENV: &[(&str, &str)] = &[("os", "Getenv"), ("os", "LookupEnv"), VIPER];
/// Its keys have no case; it reads the variable in capitals.
const VIPER: (&str, &str) = ("github.com/spf13/viper", "GetString");
const VIPER_TAG: &str = "mapstructure";
/// Tags that name the variable of a field.
const ENV_TAGS: &[&str] = &["env", "envconfig", VIPER_TAG];
const ENV_PREFIX: &str = "envPrefix:\"";
/// Most steps from one expression to the next.
const BUDGET: usize = 24;

impl<'a> Project<'a> {
    /// `callers`: the calls that lead to the function of `value`, innermost first.
    pub(in crate::extraction) fn text(
        &'a self,
        value: Place<'a>,
        callers: &[Place<'a>],
    ) -> Text<'a> {
        self.text_within(value, callers, BUDGET)
    }

    fn text_within(&'a self, value: Place<'a>, callers: &[Place<'a>], budget: usize) -> Text<'a> {
        let budget = budget.checked_sub(1).ok_or(Unknown::Value)?;
        let inner = |place: Place<'a>| self.text_within(place, callers, budget);
        let parts = || operands(value.node).into_iter().map(|node| value.at(node));
        match value.node.kind() {
            "interpreted_string_literal" | "raw_string_literal" => unquote(value.text())
                .map(str::to_string)
                .ok_or(Unknown::Value),
            "int_literal" => Ok(value.text().to_string()),
            "parenthesized_expression" | "unary_expression" => {
                parts().next().map_or(Err(Unknown::Value), inner)
            }
            "binary_expression" if is_addition(value.node, &value.file.code) => {
                parts().map(inner).collect()
            }
            "call_expression" => self.text_of_call(value, callers, budget),
            "composite_literal" => self.host_of_url(value).map_or(Err(Unknown::Value), inner),
            "identifier" => self.text_of_name(value, callers, budget),
            "selector_expression" => self.text_of_selector(value, callers, budget),
            _ => Err(Unknown::Value),
        }
    }

    /// `Host` of a `url.URL{..}`.
    fn host_of_url(&self, literal: Place<'a>) -> Option<Place<'a>> {
        let datatype = literal.field("type")?;
        let package = datatype.field("package")?.text();
        if literal.file.module_of(package)? != "net/url" || datatype.field("name")?.text() != "URL"
        {
            return None;
        }
        let elements = operands(literal.field("body")?.node).into_iter();
        let mut fields = fields(elements, &literal.file.code);
        let (_, host) = fields.find(|(name, _)| *name == "Host")?;
        Some(literal.at(host))
    }

    fn text_of_call(&'a self, call: Place<'a>, callers: &[Place<'a>], budget: usize) -> Text<'a> {
        let inner = |place: Place<'a>| self.text_within(place, callers, budget);
        let callee = call.field("function").ok_or(Unknown::Value)?;
        if let Some((name, _)) = environment_name(call.node, &call.file.code)
            && let [_, default] = call.arguments()[..]
        {
            let (name, default) = (inner(call.at(name))?, inner(default)?);
            return Ok(format!("{OPEN}{name}:{default}}}"));
        }
        let part = |name| callee.field(name).ok_or(Unknown::Value);
        let (operand, name) = (part("operand")?, part("field")?.text());
        if !self.is_import(operand) {
            // `target.String()`
            return match (name, call.arguments().is_empty()) {
                ("String", true) => inner(operand),
                _ => Err(Unknown::Value),
            };
        }
        let module = call.file.module_of(operand.text()).unwrap_or_default();
        let arguments = call.arguments();
        let first = *arguments.first().ok_or(Unknown::Value)?;
        if KEEPS_HOST.contains(&(module, name)) {
            let end = arguments.get(1).and_then(|end| inner(*end).ok());
            let end = end.unwrap_or_default();
            return inner(first).map(|t| t.strip_suffix(&end).unwrap_or(&t).to_string());
        }
        if READS_ENV.contains(&(module, name)) {
            let variable = inner(first)?;
            return Ok(match (module, name) == VIPER {
                true => format!("{OPEN}{}}}", variable.to_ascii_uppercase()),
                false => format!("{OPEN}{variable}}}"),
            });
        }
        if (module, name) == ("fmt", "Sprintf") {
            let rest = arguments[1..].iter().map(|argument| inner(*argument));
            return Ok(apply_sprintf(
                &inner(first)?,
                &rest.collect::<Result<Vec<_>, _>>()?,
            ));
        }
        Err(Unknown::Value)
    }

    fn text_of_name(&'a self, name: Place<'a>, callers: &[Place<'a>], budget: usize) -> Text<'a> {
        let code = &name.file.code;
        let own = binding(name.node, code);
        let literal = match own {
            Binding::Local { value, .. } => {
                value.filter(|v| made(*v).kind() == "composite_literal")
            }
            _ => None,
        };
        match assigned_hosts(name.node, code)[..] {
            // A pointer to a `url.URL` is no more than the URL.
            [] if literal.is_some() || !is_given_away(name.node, code) => {}
            // `u := &url.URL{Scheme: ..}` and `u.Host = ..`
            [Some(host)]
                if literal.is_some_and(|l| self.host_of_url(name.at(made(l))).is_none()) =>
            {
                return self.text_within(name.at(host), callers, budget);
            }
            _ => return Err(Unknown::Value),
        }
        let (value, callers) = self.value_of_name(name, callers, budget)?;
        self.text_within(value, &callers, budget)
    }

    /// The expression that gives the variable or parameter `name` its value.
    pub(super) fn value_of_name(
        &'a self,
        name: Place<'a>,
        callers: &[Place<'a>],
        budget: usize,
    ) -> Value<'a> {
        match binding(name.node, &name.file.code) {
            Binding::Local { value, .. } => {
                Ok((name.at(value.ok_or(Unknown::Value)?), callers.to_vec()))
            }
            Binding::Item(table, is_key) => self.item(name.at(table), is_key, callers, budget),
            Binding::Parameter { index, .. } => {
                let mut outer = callers.iter().skip_while(|caller| is_entry(caller));
                let call = outer.next().ok_or(Unknown::Caller)?;
                let argument = call.arguments().get(index).copied();
                Ok((argument.ok_or(Unknown::Value)?, outer.copied().collect()))
            }
            Binding::Closure { .. } | Binding::Receiver { .. } => Err(Unknown::Value),
            Binding::Outer => Ok((self.variable(&name.file.dir(), name.text())?, Vec::new())),
        }
    }

    /// A constant or variable of the package in `dir` that no code changes.
    fn variable(&'a self, dir: &str, name: &str) -> Result<Place<'a>, Unknown<'a>> {
        let is_changed = |at: usize| {
            let record = self.records[at];
            let assigned = &record.declared_types.assigned;
            let of_import = |target: &String| {
                let parts = target.split_once('.').filter(|(_, member)| *member == name);
                parts
                    .and_then(|(alias, _)| self.imported_dir(alias, record))
                    .as_deref()
                    == Some(dir)
            };
            self.files_in(dir).contains(&at) && assigned.contains(name)
                || assigned.iter().any(of_import)
        };
        if self.files_seeing(dir).any(is_changed) {
            return Err(Unknown::Value);
        }
        let spec = self.package_variable(dir, name).ok_or(Unknown::Value)?;
        let value = value_of(spec.node, name, &spec.file.code).ok_or(Unknown::Value)?;
        Ok(spec.at(value))
    }

    /// The value of the variable that `selector` names in an imported package.
    pub(super) fn imported_variable(
        &'a self,
        selector: Place<'a>,
    ) -> Result<Place<'a>, Unknown<'a>> {
        let part = |name| selector.field(name).ok_or(Unknown::Value).map(Place::text);
        let dir = self.imported_dir(part("operand")?, selector.file.record);
        self.variable(&dir.ok_or(Unknown::Value)?, part("field")?)
    }

    fn text_of_selector(
        &'a self,
        selector: Place<'a>,
        callers: &[Place<'a>],
        budget: usize,
    ) -> Text<'a> {
        let part = |name| selector.field(name).ok_or(Unknown::Value);
        let (operand, field) = (part("operand")?, part("field")?.text());
        if self.is_import(operand) {
            return self.text_within(self.imported_variable(selector)?, &[], budget);
        }
        let known = match self.type_of(operand) {
            Some(holder) => self.text_of_field(&holder, field, budget),
            // Of a `*url.URL`.
            None if field == "Host" => self.text_within(operand, callers, budget),
            None => Err(Unknown::Value),
        };
        if known.is_ok() {
            return known;
        }
        let of_entry = self.field_of_entry(selector, callers, budget);
        match of_entry.and_then(|(value, callers)| self.text_within(value, &callers, budget)) {
            Err(Unknown::Value) => known,
            text => text,
        }
    }

    /// `known_text_of_field`, worked out once.
    fn text_of_field(&'a self, holder: &Struct, field: &str, budget: usize) -> Text<'a> {
        let key = (holder.clone(), field.to_string());
        if let Some(known) = self.field_texts.borrow().get(&key) {
            return known.clone().ok_or(Unknown::Value);
        }
        // A field that leads back to itself has no text.
        self.field_texts.borrow_mut().insert(key.clone(), None);
        let text = self.known_text_of_field(holder, field, budget).ok();
        self.field_texts.borrow_mut().insert(key, text.clone());
        text.ok_or(Unknown::Value)
    }

    /// The variable in the tag of the field, else the only text that code gives it.
    fn known_text_of_field(&'a self, holder: &Struct, field: &str, budget: usize) -> Text<'a> {
        let declaration = self.field(holder, field).ok_or(Unknown::Value)?;
        if let Some(variable) = declaration
            .field("tag")
            .and_then(|tag| variable(tag.text()))
        {
            // The tag of a struct around it is a part of the name.
            return match self.is_in_tagged_field(holder) {
                true => Err(Unknown::Value),
                false => Ok(format!("{OPEN}{variable}}}")),
            };
        }
        let values = self.field_values(holder, field).ok_or(Unknown::Value)?;
        let mut texts = BTreeSet::new();
        for value in values {
            let mut pending = vec![Vec::new()];
            while let Some(callers) = pending.pop() {
                match self.text_within(value, &callers, budget) {
                    Ok(text) => {
                        texts.insert(text);
                        // Which of two values this struct holds is not known.
                        if texts.len() > 1 {
                            return Err(Unknown::Value);
                        }
                    }
                    Err(Unknown::Caller) => {
                        let more = self.with_callers(value, &callers);
                        if more.is_empty() {
                            return Err(Unknown::Value);
                        }
                        pending.extend(more);
                    }
                    Err(_) => return Err(Unknown::Value),
                }
            }
        }
        texts.pop_first().ok_or(Unknown::Value)
    }

    /// Whether a field that holds a `holder` has a tag that names a variable or a prefix.
    fn is_in_tagged_field(&'a self, holder: &Struct) -> bool {
        self.fields_of_type(holder).any(|field| {
            let tag = field.field("tag").map_or("", Place::text);
            variable(tag).is_some() || tag.contains(ENV_PREFIX)
        })
    }
}

/// `value` of `&value`.
fn made(value: Node<'_>) -> Node<'_> {
    value.child_by_field_name("operand").unwrap_or(value)
}

/// `AUTH_URL` of a tag like `env:"AUTH_URL,required"`.
fn variable(tag: &str) -> Option<String> {
    let tag = tag.trim_matches('`');
    ENV_TAGS.iter().find_map(|key| {
        let at = tag.find(&format!("{key}:\""))?;
        // Not the end of another key.
        let is_key = at == 0 || tag[..at].ends_with(char::is_whitespace);
        let name = tag[at + key.len() + 2..].split(['"', ',']).next()?;
        (is_key && !name.is_empty() && name != "-").then(|| match *key == VIPER_TAG {
            true => name.to_ascii_uppercase(),
            false => name.to_string(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::variable;

    #[test]
    fn variable_of_a_tag() {
        for (tag, want) in [
            ("`mapstructure:\"auth_url\"`", Some("AUTH_URL")),
            ("`json:\"a\" env:\"AUTH_URL,required\"`", Some("AUTH_URL")),
            ("`json:\"a\"`", None),
            ("`myenv:\"A\"`", None),
            ("`env:\"-\"`", None),
            ("`mapstructure:\",squash\"`", None),
        ] {
            assert_eq!(variable(tag).as_deref(), want, "{tag}");
        }
    }
}
