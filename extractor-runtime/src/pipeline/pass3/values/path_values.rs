//! String values of the expressions routes and declared clients write their paths in.

use std::collections::HashMap;

use models::{
    RestCall,
    ir::{
        ast::Expr,
        language_rules::ConstantName,
        project::{ProjectIR, TypedFileRecord},
    },
};
use statix::strings::{concat_text, join_url, split_concat};

use crate::language_rules::rules;
use crate::pipeline::pass3::environment::file_env::Env;

/// Max expressions evaluated per path; bounds constants that refer to each other.
const MAX_EVALS: usize = 64;

/// Path values, each evaluated in the file that wrote it.
pub(crate) struct PathValues<'a> {
    pub project_ir: &'a ProjectIR,
    external_constants: &'a HashMap<String, String>,
    by_path: HashMap<&'a str, &'a TypedFileRecord>,
    /// Environments of the files whose language resolves names through one.
    envs: HashMap<&'a str, Env>,
}

impl<'a> PathValues<'a> {
    pub fn new(
        project_ir: &'a ProjectIR,
        external_constants: &'a HashMap<String, String>,
        envs: HashMap<&'a str, Env>,
    ) -> Self {
        let files = project_ir.files.iter();
        Self {
            project_ir,
            external_constants,
            by_path: files.map(|f| (f.file_path.as_str(), f)).collect(),
            envs,
        }
    }

    /// Value of a `+` concatenation written in `file`; `None` unless every operand resolves.
    pub fn eval(&self, expr: &str, file: &str) -> Option<String> {
        self.eval_in(expr, file, None, &mut 0)
    }

    /// `eval` where a name may be a constant of a type in `file` itself.
    pub fn eval_own(&self, expr: &str, file: &TypedFileRecord) -> Option<String> {
        let mut names = split_concat(expr).into_iter();
        let class = names.find_map(|name| file.declared_types.declaring(name));
        self.eval_in(expr, &file.file_path, class, &mut 0)
    }

    /// `call` with its target joined from `uri_parts`, if it has any and all resolve.
    pub fn with_target(&self, call: &RestCall) -> RestCall {
        let mut call = call.clone();
        let parts = std::mem::take(&mut call.uri_parts);
        let values: Option<Vec<String>> = parts
            .iter()
            .map(|part| self.eval(&part.expr, &part.file_path))
            .collect();
        if let Some(values) = values.filter(|v| !v.is_empty()) {
            let url = values
                .iter()
                .fold(String::new(), |url, v| join_url(&url, v));
            call.target_uri = format!("\"{url}\"");
        }
        call
    }

    /// `class`: type the expression is written in, if known.
    fn eval_in(
        &self,
        expr: &str,
        file: &str,
        class: Option<&str>,
        evals: &mut usize,
    ) -> Option<String> {
        *evals += 1;
        if *evals > MAX_EVALS {
            return None;
        }
        concat_text(expr, &mut |name| self.eval_name(name, file, class, evals))
    }

    fn eval_name(
        &self,
        name: &str,
        file: &str,
        class: Option<&str>,
        evals: &mut usize,
    ) -> Option<String> {
        let record = self.by_path.get(file)?;
        match rules(record.language).constant(name, class, record, &self.project_ir.files) {
            ConstantName::ByName => env_literal(name, self.envs.get(file)?),
            ConstantName::Declared { file, class, value } => {
                self.eval_in(value, file, Some(class), evals)
            }
            // Only a value supplied from outside may still define it.
            ConstantName::Undeclared => self
                .external_constants
                .get(name)
                .filter(|_| !self.project_ir.constants.contains_key(name))
                .map(|v| v.trim_matches(['"', '\'']).to_string()),
        }
    }
}

/// String value of a name: exact env key.
fn env_literal(name: &str, env: &Env) -> Option<String> {
    match env.get(name) {
        Some((_, Expr::Literal(value))) if !is_raw_fstring(value) => Some(value.clone()),
        _ => None,
    }
}

pub(crate) fn is_raw_fstring(value: &str) -> bool {
    value.starts_with("f\"") || value.starts_with("f'")
}

#[cfg(test)]
mod tests {
    use models::ir::ast::Expr;

    use super::{Env, env_literal};

    fn env(entries: &[(&str, Expr)]) -> Env {
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), (None, v.clone())))
            .collect()
    }

    #[test]
    fn eval_env_literal_by_exact_key() {
        let env = env(&[
            ("BASE", Expr::Literal("/chained".to_string())),
            ("settings.base", Expr::Literal("/external".to_string())),
        ]);
        assert_eq!(env_literal("BASE", &env).as_deref(), Some("/chained"));
        assert_eq!(
            env_literal("settings.base", &env).as_deref(),
            Some("/external")
        );
    }

    #[test]
    fn eval_rejects_unknown_raw_fstring_and_non_literal() {
        let env = env(&[
            ("RAW", Expr::Literal("f\"/x/{Y}\"".to_string())),
            ("NOT_LITERAL", Expr::Var("y".to_string())),
        ]);
        for expr in ["unknown", "RAW", "NOT_LITERAL", "ROOT + \"/x\""] {
            assert_eq!(env_literal(expr, &env), None, "{expr}");
        }
    }
}
