//! The SDG as one HTML page that needs no other file and no network.

mod data;
mod source;
mod text;

#[cfg(test)]
mod tests;

use std::path::Path;

use agentic_models::Matches;
use anyhow::{Context, Result};
use models::configuration::ServiceDescription;
use models::ir::project::ProjectIR;
use serde::Serialize;

const TEMPLATE: &str = include_str!("../../assets/page/template.html");
const PARTS: [(&str, &str); 9] = [
    ("CSS", include_str!("../../assets/page/page.css")),
    (
        "CYTOSCAPE",
        include_str!("../../assets/page/vendor/cytoscape.min.js"),
    ),
    (
        "LAYOUT_BASE",
        include_str!("../../assets/page/vendor/layout-base.js"),
    ),
    (
        "COSE_BASE",
        include_str!("../../assets/page/vendor/cose-base.js"),
    ),
    (
        "FCOSE",
        include_str!("../../assets/page/vendor/cytoscape-fcose.js"),
    ),
    ("GRAPH_JS", include_str!("../../assets/page/graph.js")),
    ("PANEL_JS", include_str!("../../assets/page/panel.js")),
    ("PAGE_JS", include_str!("../../assets/page/page.js")),
    (
        "NOTICES",
        include_str!("../../assets/page/vendor/NOTICES.md"),
    ),
];

pub fn html(
    matches: &Matches,
    project: &ProjectIR,
    services: &[ServiceDescription],
    dir: &Path,
) -> Result<String> {
    fill(&json(&data::page(matches, project, services, dir))?)
}

/// The template with its `{{NAME}}` marks filled. What is filled in is not searched for marks.
fn fill(data: &str) -> Result<String> {
    let mut pieces = TEMPLATE.split("{{");
    let mut out = pieces.next().unwrap_or_default().to_string();
    for piece in pieces {
        let (name, rest) = piece.split_once("}}").context("open mark in template")?;
        match PARTS.iter().find(|(part, _)| *part == name) {
            Some(("NOTICES", text)) => out += &escape(text),
            Some((_, text)) => out += text,
            None if name == "DATA" => out += data,
            None => anyhow::bail!("unknown mark {name} in template"),
        }
        out += rest;
    }
    Ok(out)
}

/// JSON that cannot end or change the script element it stands in. These characters occur in
/// strings only, where `\u` is the same character.
fn json(data: &impl Serialize) -> Result<String> {
    let json = serde_json::to_string(data)?;
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        match c {
            '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => {
                out += &format!("\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
