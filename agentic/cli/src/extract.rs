//! Passes 1-3 with no LLM, as the baseline `cli` runs them. Keeps the
//! project and each call's operand bindings for the Jev tools.

use std::collections::HashMap;
use std::path::Path;

use agentic_models::{CodeElement, PointId};
use anyhow::Result;
use env_scraper::{ScopedEnv, pulled_hosts};
use extractor_runtime::attribution::attribute;
use extractor_runtime::pipeline::pass3::{
    OperandBindings, env_lookups, evaluate_with_bindings, pass_attr, pass_module,
};
use extractor_runtime::pipeline::{
    build_project_ir_of, collect_files, collect_syntactic_records, context_paths, local_ports,
    login_calls, placeholders, routes,
};
use models::RestCall;
use models::configuration::{Attribution, ServiceDescription};
use models::ir::evaluted::EvaluatedIR;
use models::ir::project::ProjectIR;

pub struct Extracted {
    pub project: ProjectIR,
    pub ir: EvaluatedIR,
    /// Services owning files outside every base directory, by imports.
    pub attribution: Attribution,
    pub bindings: HashMap<PointId, OperandBindings>,
}

pub fn extract(
    project: &Path,
    services: &[ServiceDescription],
    constants: &HashMap<String, String>,
) -> Result<Extracted> {
    let paths = collect_files(project)?;
    let mut scopes = placeholders::scopes(&paths);
    let local_ports = local_ports::owners(services, &scopes);
    scopes.local_ports = local_ports.keys().cloned().collect();
    let env = ScopedEnv::scrape(project).with_deployment(project, services);
    let pulled_hosts = pulled_hosts(project, services);
    let mut config_routes = routes::collect(&paths, &scopes, &env);
    // Only drops the names the user set: no scraped value becomes a project constant.
    let env = env.layer_under(&mut constants.clone());
    let mut records = collect_syntactic_records(paths.clone(), false)?;
    placeholders::bind_configuration(&mut records, &scopes);
    placeholders::bind_clients(&mut records, &scopes, (&env, constants));
    let mut project = build_project_ir_of(records, services);
    context_paths::apply_application_paths(&mut project, services);
    config_routes.extend(routes::from_code(&project.files, &env, constants));
    let mut attribution = attribute(&project, services);
    attribution.hosts = env.deployment().hosts.clone();
    attribution.local_ports = local_ports;
    let mut attrs = pass_attr::resolve_all(&project, constants);
    env_lookups::bind(&mut attrs, &project, constants, &env);
    let module_consts = pass_module::resolve_all(&project, constants, &attrs);
    let (mut ir, bindings) =
        evaluate_with_bindings(&project, constants, &attrs, &module_consts, Some(services));
    placeholders::resolve_message_edges(&mut ir, &scopes);
    context_paths::apply_context_paths(&mut ir, &scopes);
    ir.restcalls
        .extend(login_calls::collect(&paths, &scopes, (&env, constants)));
    ir.config_routes = config_routes;
    ir.pulled_hosts = pulled_hosts;
    let bindings = by_point(&ir.restcalls, bindings);
    Ok(Extracted {
        project,
        ir,
        attribution,
        bindings,
    })
}

/// `bindings[i]` belongs to `restcalls[i]`; empty ones are left out, equal ids keep the first.
fn by_point(
    restcalls: &[RestCall],
    bindings: Vec<OperandBindings>,
) -> HashMap<PointId, OperandBindings> {
    let mut out = HashMap::new();
    for (rc, b) in restcalls
        .iter()
        .zip(bindings)
        .filter(|(_, b)| !b.is_empty())
    {
        let id = CodeElement::RestCall(rc.clone()).point_id();
        out.entry(id).or_insert(b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_keyed_by_point_id() {
        let rc = |target: &str| RestCall {
            file_path: "a/client.py".into(),
            target_uri: target.into(),
            ..Default::default()
        };
        let calls = [rc("{x}/a"), rc("{y}/b")];
        let bound = |k: &str| OperandBindings::from([(k.to_string(), "settings.v".to_string())]);
        let map = by_point(&calls, vec![bound("x"), bound("y")]);
        let id = CodeElement::RestCall(calls[1].clone()).point_id();
        assert_eq!(map[&id], bound("y"));
    }
}
