//! `Callers` action: call sites of the enclosing function, with the caller's body.

use std::path::Path;

use models::ir::{language::Language, project::TypedFileRecord};
use models::{Argument, ParsedCallStatement};

use super::site::{read_span, strip_args};
use super::{FactCtx, fact_path, scoped_files};

/// Lines of a caller body before the call are always shown; lines after it
/// only fill the body up to this many.
const BODY_FILL_LINES: usize = 40;
/// Call sites shown; the rest are counted.
const MAX_SITES: usize = 5;

pub(super) fn enclosing_name<'a>(ctx: &FactCtx<'a>) -> Option<&'a str> {
    ctx.project_ir
        .enclosing_callable(&ctx.subject.file, &ctx.subject.function_hash)
        .map(|c| bare_name(&c.metadata.name))
}

/// Java `Response doPreserve(String url)`, Python `fetch_case(self, id)` and
/// Go `fetch` all give the bare name.
fn bare_name(header: &str) -> &str {
    let before = header.split('(').next().unwrap_or(header).trim();
    before.split_whitespace().next_back().unwrap_or(before)
}

/// One block per call site: the call line, then the calling function's body.
pub(super) fn callers_lines(ctx: &FactCtx) -> Vec<String> {
    let Some(name) = enclosing_name(ctx) else {
        return vec![];
    };
    let mut sites = Vec::new();
    for f in scoped_files(ctx).filter(|f| sees_subject(ctx, f)) {
        for c in &f.call_statements {
            let m = &c.metadata;
            let callee = strip_args(&m.function_name);
            if m.is_decorator || callee.rsplit('.').next() != Some(name) {
                continue;
            }
            let rel = fact_path(&f.file_path, ctx.config);
            let head = format!(
                "{rel}: in {}: {callee}({})",
                m.enclosing_function_name.as_deref().unwrap_or("<module>"),
                render_args(&m.arguments)
            );
            sites.push((is_test_file(&rel), head, f.file_path.as_str(), c));
        }
    }
    sites.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let more = sites.len().saturating_sub(MAX_SITES);
    let mut out: Vec<String> = sites
        .into_iter()
        .take(MAX_SITES)
        .map(|(_, head, path, c)| {
            caller_body(path, c)
                .iter()
                .fold(head, |acc, l| format!("{acc}\n    {l}"))
        })
        .collect();
    if more > 0 {
        out.push(format!("... {more} more call sites"));
    }
    out
}

/// `path` is service-relative. A directory starting with `test`, or a `test_*`, `*_test.go`,
/// `*Test.java` or `*Tests.java` file name.
fn is_test_file(path: &str) -> bool {
    let p = Path::new(path);
    let in_test_dir = p
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .any(|c| c.as_os_str().to_string_lossy().starts_with("test"));
    let name = p
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    in_test_dir
        || name.starts_with("test_")
        || name.ends_with("_test.go")
        || name.ends_with("Test.java")
        || name.ends_with("Tests.java")
}

/// `f` can call into the subject's file: it is that file, imports it, or,
/// for Java and Go, shares its directory (package scope needs no import).
/// Go imports packages: an import path ending in the subject's directory counts.
/// A Java wildcard import of the subject's package counts too.
fn sees_subject(ctx: &FactCtx, f: &TypedFileRecord) -> bool {
    let subject = ctx.subject.file.as_str();
    if f.file_path == subject {
        return true;
    }
    let package_scoped = matches!(f.language, Language::Java | Language::Go);
    let subject_dir = Path::new(subject).parent();
    if package_scoped && Path::new(&f.file_path).parent() == subject_dir {
        return true;
    }
    // ponytail: last path segment only; collides if one service has two same-named packages.
    let package = subject_dir
        .and_then(Path::file_name)
        .and_then(|n| n.to_str());
    if f.language == Language::Go
        && let Some(package) = package
        && f.imports
            .iter()
            .any(|i| i.orig_module.rsplit('/').next() == Some(package))
    {
        return true;
    }
    let subject_dir_str = subject_dir.map_or(String::new(), |d| d.to_string_lossy().into_owned());
    if f.language == Language::Java
        && f.imports.iter().any(|i| {
            i.orig_name == "*"
                && subject_dir_str.ends_with(&format!("/{}", i.orig_module.replace('.', "/")))
        })
    {
        return true;
    }
    f.imports.iter().any(|i| {
        ctx.project_ir
            .import_graph
            .lookup(&f.file_path, &i.codeword)
            .is_some_and(|r| r.source_file == subject)
    })
}

/// Body lines of the function enclosing call `c`; empty without a span.
fn caller_body(file_path: &str, c: &ParsedCallStatement) -> Vec<String> {
    let Some(span) = &c.function_span else {
        return vec![];
    };
    let Some(body) = read_span(file_path, span) else {
        return vec![];
    };
    let offset = (c.call_span.start_byte as usize).checked_sub(span.start_byte as usize);
    shape(&body, offset)
}

/// Every line through the one holding byte `call_offset`, then lines after
/// it up to `BODY_FILL_LINES` in all; `...` marks lines left out.
/// An unknown offset keeps the first `BODY_FILL_LINES` lines.
fn shape(body: &str, call_offset: Option<usize>) -> Vec<String> {
    let lines: Vec<&str> = body.lines().collect();
    let call_line = call_offset
        .and_then(|o| body.get(..o))
        .map_or(0, |before| before.matches('\n').count());
    let keep = (call_line + 1).max(BODY_FILL_LINES).min(lines.len());
    let mut out: Vec<String> = lines[..keep].iter().map(|l| l.to_string()).collect();
    if keep < lines.len() {
        out.push("...".to_string());
    }
    out
}

fn render_args(args: &[Argument]) -> String {
    args.iter()
        .map(|a| {
            if a.assigned_variable.is_empty() {
                a.value.clone()
            } else {
                format!("{}={}", a.assigned_variable, a.value)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Explored, fetch};
    use super::{bare_name, shape};
    use crate::pipeline::facts::test_fixtures::{ORIGIN, World, file, world};
    use models::ir::language::Language;

    /// The fixture call has no `function_span`: the call line only, no body.
    #[test]
    fn callers_show_call_sites_with_args() {
        let w = world();
        let ctx = w.ctx();
        let fact = fetch(&ctx, &Action::Callers, &mut Explored::new(ORIGIN));
        assert_eq!(
            fact.1,
            "proj/caller/api.py: in get_case: self.client.fetch_case(case_id)"
        );
    }

    fn fetch_callers(w: &World) -> String {
        fetch(&w.ctx(), &Action::Callers, &mut Explored::new(ORIGIN)).1
    }

    fn api_file(w: &mut World) -> &mut models::ir::project::TypedFileRecord {
        w.ir.files
            .iter_mut()
            .find(|f| f.file_path == "/proj/caller/api.py")
            .expect("api file")
    }

    #[test]
    fn decorator_call_is_skipped() {
        let mut w = world();
        let api = api_file(&mut w);
        let mut deco = api.call_statements[0].clone();
        deco.metadata.function_name = "app.fetch_case".into();
        deco.metadata.enclosing_function_name = Some("routes".into());
        deco.metadata.is_decorator = true;
        api.call_statements.push(deco);
        assert!(!fetch_callers(&w).contains("routes"));
    }

    #[test]
    fn non_importing_file_is_skipped() {
        let mut w = world();
        let site = api_file(&mut w).call_statements[0].clone();
        let mut other = file("/proj/caller/other.py", Language::Python);
        other.call_statements.push(site);
        w.ir.files.push(other);
        let fact = fetch_callers(&w);
        assert!(fact.contains("proj/caller/api.py"), "{fact}");
        assert!(!fact.contains("other.py"), "{fact}");
    }

    #[test]
    fn many_call_sites_are_counted() {
        let mut w = world();
        let api = api_file(&mut w);
        let site = api.call_statements[0].clone();
        for i in 0..7 {
            let mut c = site.clone();
            c.metadata.enclosing_function_name = Some(format!("caller_{i}"));
            api.call_statements.push(c);
        }
        let fact = fetch_callers(&w);
        let lines: Vec<&str> = fact.lines().collect();
        assert_eq!(lines.len(), 6, "{fact}");
        assert_eq!(lines[5], "... 3 more call sites");
    }

    #[test]
    fn test_callers_are_listed_last() {
        let mut w = world();
        let site = api_file(&mut w).call_statements[0].clone();
        w.ir.files.retain(|f| f.file_path != "/proj/caller/api.py");
        for (i, dir) in [
            "tests", "tests", "tests", "tests", "x_app", "x_app", "x_app",
        ]
        .iter()
        .enumerate()
        {
            let path = format!("/proj/caller/{dir}/m{i}.py");
            let mut f = file(&path, Language::Python);
            f.call_statements.push(site.clone());
            w.ir.files.push(f);
            w.link(&path, "client", ORIGIN);
        }
        let fact = fetch_callers(&w);
        let lines: Vec<&str> = fact.lines().collect();
        assert!(lines[..3].iter().all(|l| l.contains("x_app/")), "{fact}");
        assert!(lines[3].contains("tests/"), "{fact}");
        assert_eq!(lines[5], "... 2 more call sites");
    }

    #[test]
    fn bare_name_of_each_header_form() {
        assert_eq!(
            bare_name("Response doPreserve(String url, HttpEntity p)"),
            "doPreserve"
        );
        assert_eq!(bare_name("<T> List<T> f(int a)"), "f");
        assert_eq!(bare_name("fetch_case(self, case_id)"), "fetch_case");
        assert_eq!(bare_name("fetch"), "fetch");
    }

    fn body(n: usize) -> String {
        (1..=n)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Byte offset of line `n` (1-based) in `body`.
    fn line_offset(body: &str, n: usize) -> usize {
        body.find(&format!("l{n}\n")).expect("line")
    }

    #[test]
    fn late_call_keeps_every_line_before_it() {
        let b = body(100);
        let out = shape(&b, Some(line_offset(&b, 60)));
        assert_eq!(out.len(), 61);
        assert_eq!(
            (out[0].as_str(), out[59].as_str(), out[60].as_str()),
            ("l1", "l60", "...")
        );
    }

    #[test]
    fn early_call_fills_to_forty() {
        let b = body(100);
        let out = shape(&b, Some(line_offset(&b, 10)));
        assert_eq!(out.len(), 41);
        assert_eq!((out[39].as_str(), out[40].as_str()), ("l40", "..."));
    }

    #[test]
    fn short_body_is_whole() {
        let b = body(25);
        let out = shape(&b, Some(line_offset(&b, 20)));
        assert_eq!(out.len(), 25);
        assert_eq!(out[24], "l25");
    }
}
