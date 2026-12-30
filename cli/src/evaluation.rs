//! From source files to evaluated code elements, before a resolver fills in values.

use std::{collections::HashMap, path::PathBuf};

use anyhow::Result;
use env_scraper::ScopedEnv;
use extractor_runtime::pipeline::{
    build_project_ir_of, collect_syntactic_records, login_calls,
    pass3::{OperandBindings, evaluate_with_bindings, pass_attr, pass_module},
    placeholders,
};
use models::{
    configuration::ServiceDescription,
    ir::{evaluted::EvaluatedIR, project::ProjectIR},
};

/// The project of `paths`, what it evaluates to, and the operand bindings of each REST call there.
pub(crate) fn evaluate_paths(
    paths: Vec<PathBuf>,
    external_constants: &HashMap<String, String>,
    scraped: &ScopedEnv,
    services: &[ServiceDescription],
    report_progress: bool,
) -> Result<(ProjectIR, EvaluatedIR, Vec<OperandBindings>)> {
    let scopes = placeholders::scopes(&paths);
    let mut file_records = collect_syntactic_records(paths.clone(), report_progress)?;
    placeholders::bind_configuration(&mut file_records, &scopes);
    placeholders::bind_clients(&mut file_records, &scopes, (scraped, external_constants));
    let project_ir = build_project_ir_of(file_records, services);
    let per_file_attrs = pass_attr::resolve_all_scoped(&project_ir, external_constants, scraped);
    let per_file_module_consts =
        pass_module::resolve_all(&project_ir, external_constants, &per_file_attrs);

    let (mut evaluated_ir, mut bindings) = evaluate_with_bindings(
        &project_ir,
        external_constants,
        &per_file_attrs,
        &per_file_module_consts,
        None,
    );
    placeholders::resolve_message_edges(&mut evaluated_ir, &scopes);
    let login_calls = login_calls::collect(&paths, &scopes, (scraped, external_constants));
    evaluated_ir.restcalls.extend(login_calls);
    bindings.resize_with(evaluated_ir.restcalls.len(), OperandBindings::new);
    Ok((project_ir, evaluated_ir, bindings))
}
