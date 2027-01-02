//! What the page shows: `Matches` without ids, hashes and arguments, with languages, lines and code.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use agentic_models::{
    Address, CodeElement, ConnectionPoint, Fact, InteractionKind, Link, MatchSource, Matches,
    Protocol,
};
use models::configuration::{ServiceDescription, assign_service};
use models::ir::language::Language;
use models::ir::project::ProjectIR;
use models::{HttpMethod, MessageRole};
use serde::Serialize;

use super::source::{Place, Sources};
use super::text::Paths;

/// Of a line of code.
const MAX_CHARS: usize = 300;

#[derive(Serialize)]
pub struct Page {
    project: String,
    services: Vec<Service>,
    dependencies: Vec<Dependency>,
    unmatched: Vec<LeftOut>,
    excluded: Vec<LeftOut>,
}

#[derive(Serialize)]
struct Service {
    name: String,
    language: &'static str,
    endpoints: Vec<Endpoint>,
}

#[derive(Serialize)]
struct Endpoint {
    address: String,
    file: String,
    function: String,
}

#[derive(Serialize)]
struct Dependency {
    source: String,
    target: String,
    protocol: Protocol,
    kind: InteractionKind,
    links: Vec<PageLink>,
}

#[derive(Serialize)]
struct PageLink {
    initiator: Point,
    receiver: Option<Point>,
    kind: InteractionKind,
    match_source: MatchSource,
    evidence: Vec<Evidence>,
}

#[derive(Serialize)]
struct Point {
    service: String,
    protocol: Protocol,
    element: &'static str,
    address: String,
    file: String,
    /// The framework for a route.
    function: String,
    place: Option<Place>,
}

#[derive(Serialize)]
struct Evidence {
    tool: String,
    args: String,
    text: String,
}

/// A call without a link.
#[derive(Serialize)]
struct LeftOut {
    point: Point,
    reason: String,
    note: String,
    evidence: Vec<Evidence>,
}

pub fn page(
    matches: &Matches,
    project: &ProjectIR,
    services: &[ServiceDescription],
    dir: &Path,
) -> Page {
    let b = Builder {
        paths: Paths::new(dir),
        sources: Sources::new(project),
    };
    let languages = languages(project, services);
    let unmatched = matches.unmatched.iter();
    let unmatched = unmatched.map(|u| b.left_out(&u.point, &u.reason, &u.note, &u.evidence));
    let excluded = matches.excluded.iter();
    let excluded = excluded.map(|e| b.left_out(&e.point, &e.reason, &e.note, &e.evidence));
    Page {
        project: b.paths.project_name(),
        services: matches
            .sdg
            .services
            .iter()
            .map(|s| Service {
                name: s.name.clone(),
                language: languages.get(s.name.as_str()).copied().unwrap_or("Other"),
                endpoints: s.endpoints.iter().map(|e| b.endpoint(e)).collect(),
            })
            .collect(),
        dependencies: matches
            .sdg
            .dependencies
            .iter()
            .map(|d| Dependency {
                source: d.source.0.clone(),
                target: d.target.0.clone(),
                protocol: d.protocol,
                kind: d.kind,
                links: d.links.iter().map(|l| b.link(l)).collect(),
            })
            .collect(),
        unmatched: unmatched.collect(),
        excluded: excluded.collect(),
    }
}

/// Service -> the language of most of its files; of equals, the first by name.
fn languages<'s>(
    project: &ProjectIR,
    services: &'s [ServiceDescription],
) -> HashMap<&'s str, &'static str> {
    let mut counts: HashMap<&str, BTreeMap<&'static str, usize>> = HashMap::new();
    for file in &project.files {
        let language = match file.language {
            Language::Java => "Java",
            Language::Python => "Python",
            Language::Go => "Go",
            Language::Unknown => continue,
        };
        if let Some(service) = assign_service(&file.file_path, services) {
            let of_service = counts.entry(&service.name).or_default();
            *of_service.entry(language).or_default() += 1;
        }
    }
    let most = |of: BTreeMap<&'static str, usize>| {
        // `max_by_key` keeps the last of equals.
        let most = of.into_iter().rev().max_by_key(|(_, n)| *n);
        most.map(|(language, _)| language)
    };
    let counts = counts.into_iter();
    counts.filter_map(|(s, of)| Some((s, most(of)?))).collect()
}

struct Builder<'a> {
    paths: Paths,
    sources: Sources<'a>,
}

impl Builder<'_> {
    fn endpoint(&self, e: &models::Endpoint) -> Endpoint {
        Endpoint {
            address: self.paths.text(&http(&e.http_method, &e.uri)),
            file: self.paths.file(&e.file_path),
            function: self.function(&e.function_name),
        }
    }

    fn link(&self, link: &Link) -> PageLink {
        PageLink {
            initiator: self.point(&link.initiator),
            receiver: link.receiver.as_ref().map(|r| self.point(r)),
            kind: link.kind,
            match_source: link.match_source,
            evidence: self.evidence(&link.evidence),
        }
    }

    fn left_out(
        &self,
        point: &ConnectionPoint,
        reason: &impl std::fmt::Debug,
        note: &str,
        evidence: &[Fact],
    ) -> LeftOut {
        LeftOut {
            point: self.point(point),
            reason: format!("{reason:?}"),
            note: self.paths.text(note),
            evidence: self.evidence(evidence),
        }
    }

    fn point(&self, p: &ConnectionPoint) -> Point {
        let element = match &p.element {
            CodeElement::RestCall(_) => "REST call",
            CodeElement::Endpoint(_) => "Endpoint",
            CodeElement::Message(m) => match (p.protocol, &m.role) {
                (Protocol::Grpc, MessageRole::Producer) => "gRPC call",
                (Protocol::Grpc, _) => "gRPC service",
                (_, MessageRole::Producer) => "Message producer",
                _ => "Message consumer",
            },
            CodeElement::Route(_) => "Route",
        };
        let mut place = self.sources.place(&p.element);
        for line in place.iter_mut().flat_map(|p| &mut p.code.lines) {
            // Cut last: half a path would stay.
            *line = self.paths.text(line).chars().take(MAX_CHARS).collect();
        }
        Point {
            service: p.service.0.clone(),
            protocol: p.protocol,
            element,
            address: self.paths.text(&address(p)),
            file: self.paths.file(p.element.file()),
            function: self.function(p.element.function_name()),
            place,
        }
    }

    /// The signature on one line.
    fn function(&self, name: &str) -> String {
        let words: Vec<&str> = name.split_whitespace().collect();
        self.paths.text(&words.join(" "))
    }

    fn evidence(&self, facts: &[Fact]) -> Vec<Evidence> {
        let text = |s: &str| self.paths.text(s);
        let evidence = facts.iter().map(|f| Evidence {
            tool: f.tool.clone(),
            args: text(&f.args),
            text: text(&f.text),
        });
        evidence.collect()
    }
}

fn address(p: &ConnectionPoint) -> String {
    match &p.address {
        Address::Http { method, host, path } => {
            let host = host.as_deref().unwrap_or_default();
            let gap = if host.is_empty() || path.is_empty() || path.starts_with('/') {
                ""
            } else {
                "/"
            };
            let uri = format!("{host}{gap}{path}");
            method.as_ref().map_or(uri.clone(), |m| http(m, &uri))
        }
        Address::Rpc { service, method } if method.is_empty() => service.clone(),
        other => agentic_tools::address_key(other),
    }
}

fn http(method: &HttpMethod, uri: &str) -> String {
    match method {
        HttpMethod::Unknown => uri.to_string(),
        known => format!("{known:?} {uri}"),
    }
}
