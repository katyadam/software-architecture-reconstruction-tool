use std::{
    collections::HashMap,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use serde::Deserialize;

use super::{adapter_process, registry::CallGraphProvider};
use models::call_graph::{
    CallGraphOutcome, CallGraphRequest, CallGraphStatus, Language as CgLanguage, MethodRef,
    RawCallEdge,
};

const PROVIDER_ID: &str = "js-typescript";
const ALGORITHM: &str = "amd-typescript";

pub enum JsCallGraphStatus {
    Ok,
    NotInstalled,
    Failed,
}

pub struct JsCallGraphResult {
    pub status: JsCallGraphStatus,
    pub edges: Vec<JsCallEdge>,
    pub modules: Vec<JsModuleRecord>,
    pub diagnostics: Vec<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsCallEdge {
    pub caller_module: String,
    pub caller_method: String,
    pub callee_alias: String,
    pub callee_method: String,
    pub source_path: String,
    pub source_line: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsModuleRecord {
    pub module_path: String,
    pub source_path: String,
    pub class_name: String,
    pub methods: Vec<String>,
    #[serde(default)]
    pub imports: Vec<JsImportRecord>,
}

#[derive(Debug, Deserialize)]
pub struct JsImportRecord {
    pub path: String,
    pub alias: String,
}

#[derive(Deserialize)]
struct Outcome {
    status: String,
    #[serde(default)]
    edges: Vec<JsCallEdge>,
    #[serde(default)]
    modules: Vec<JsModuleRecord>,
    #[serde(default)]
    diagnostics: Vec<String>,
}

pub struct JsCallGraphProvider {
    script_path: std::path::PathBuf,
    timeout: Duration,
}

impl JsCallGraphProvider {
    pub fn new(script_path: impl Into<std::path::PathBuf>, timeout: Duration) -> Self {
        Self {
            script_path: script_path.into(),
            timeout,
        }
    }

    pub fn analyze_project(&self, source_root: &Path) -> JsCallGraphResult {
        if self.timeout.is_zero() {
            return early(JsCallGraphStatus::Ok, "js-callgraph skipped (timeout=0)", 0);
        }
        let start = Instant::now();
        if !self.script_path.exists() {
            return early(
                JsCallGraphStatus::NotInstalled,
                format!(
                    "js-callgraph script not found: {} — run `npm run build` in js-callgraph/",
                    self.script_path.display()
                ),
                start.elapsed().as_millis() as u64,
            );
        }
        let mut cmd = Command::new("node");
        cmd.arg(&self.script_path)
            .args(["--source-dir", &source_root.to_string_lossy()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        adapter_process::isolate_process_group(&mut cmd);
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return early(
                    JsCallGraphStatus::NotInstalled,
                    format!("node not found in PATH: {e}"),
                    start.elapsed().as_millis() as u64,
                );
            }
            Err(e) => {
                return early(
                    JsCallGraphStatus::Failed,
                    format!("failed to start js-callgraph: {e}"),
                    start.elapsed().as_millis() as u64,
                );
            }
        };
        let output = adapter_process::wait_for_output(child, self.timeout, "js-callgraph");
        let duration_ms = start.elapsed().as_millis() as u64;
        match output {
            Err(e) => early(JsCallGraphStatus::Failed, e, duration_ms),
            Ok(out) => match serde_json::from_slice::<Outcome>(&out.stdout) {
                Ok(parsed) => JsCallGraphResult {
                    status: if parsed.status == "ok" {
                        JsCallGraphStatus::Ok
                    } else {
                        JsCallGraphStatus::Failed
                    },
                    edges: parsed.edges,
                    modules: parsed.modules,
                    diagnostics: parsed.diagnostics,
                    duration_ms,
                },
                Err(_) => early(
                    JsCallGraphStatus::Failed,
                    format!(
                        "js-callgraph produced invalid JSON: {}",
                        tail(&String::from_utf8_lossy(&out.stderr))
                    ),
                    duration_ms,
                ),
            },
        }
    }
}

fn early(status: JsCallGraphStatus, msg: impl Into<String>, duration_ms: u64) -> JsCallGraphResult {
    JsCallGraphResult {
        status,
        edges: vec![],
        modules: vec![],
        diagnostics: vec![msg.into()],
        duration_ms,
    }
}

fn tail(text: &str) -> &str {
    let start = text.len().saturating_sub(2048);
    let mut s = start;
    while s < text.len() && !text.is_char_boundary(s) {
        s += 1;
    }
    &text[s..]
}

impl CallGraphProvider for JsCallGraphProvider {
    fn language(&self) -> CgLanguage {
        CgLanguage::JavaScript
    }

    fn analyze(&self, request: &CallGraphRequest) -> CallGraphOutcome {
        let root = Path::new(&request.source_root);
        let result = self.analyze_project(root);
        let mut outcome = CallGraphOutcome::ok(request.clone(), PROVIDER_ID, ALGORITHM);
        outcome.diagnostics = result.diagnostics;
        match result.status {
            JsCallGraphStatus::NotInstalled => {
                outcome.status = CallGraphStatus::Unsupported;
            }
            JsCallGraphStatus::Failed => {
                outcome.status = CallGraphStatus::Failed;
            }
            JsCallGraphStatus::Ok => {
                outcome.edges = convert_edges(&result.edges, &result.modules);
            }
        }
        outcome
    }
}

fn convert_edges(edges: &[JsCallEdge], modules: &[JsModuleRecord]) -> Vec<RawCallEdge> {
    let module_to_class: HashMap<&str, &str> = modules
        .iter()
        .map(|m| (m.module_path.as_str(), m.class_name.as_str()))
        .collect();

    // Per-module alias → module_path index built from each module's import list
    let alias_index: HashMap<(&str, &str), &str> = modules
        .iter()
        .flat_map(|m| {
            m.imports
                .iter()
                .map(move |imp| ((m.module_path.as_str(), imp.alias.as_str()), imp.path.as_str()))
        })
        .collect();

    edges
        .iter()
        .map(|e| {
            let caller_class = module_to_class
                .get(e.caller_module.as_str())
                .copied()
                .unwrap_or(&e.caller_module);

            // Resolve callee alias: look up the import path, then its class name
            let callee_key = (e.caller_module.as_str(), e.callee_alias.as_str());
            let callee_class = alias_index
                .get(&callee_key)
                .and_then(|path| module_to_class.get(*path))
                .copied()
                .unwrap_or(&e.callee_alias);

            RawCallEdge {
                caller: MethodRef {
                    language: CgLanguage::JavaScript,
                    declaring_type: caller_class.to_string(),
                    member_name: e.caller_method.clone(),
                    descriptor: String::new(),
                    source_path: Some(e.source_path.clone()),
                    source_line: Some(e.source_line),
                },
                callee: MethodRef {
                    language: CgLanguage::JavaScript,
                    declaring_type: callee_class.to_string(),
                    member_name: e.callee_method.clone(),
                    descriptor: String::new(),
                    source_path: Some(e.source_path.clone()),
                    source_line: Some(e.source_line),
                },
                provider_id: PROVIDER_ID.to_string(),
                algorithm: ALGORITHM.to_string(),
                confidence: None,
            }
        })
        .collect()
}
