//! `f ? "a" : "b"` or a `switch` as a destination: a message can go to both.

use models::{DestinationField, MessageEdge, ir::ast::Expr, ir::project::Sited};
use statix::java::parser::parse_expression;

use crate::extraction::restcalls::evaluation::service_lookup::{has_source, source};

/// `edge` once for each side of a choice that is a text or a name.
// ponytail: only the first choice of several: which sides of two belong together is not known.
pub(super) fn each_side(edge: Sited<MessageEdge>) -> Vec<Sited<MessageEdge>> {
    let choice = DestinationField::ALL.into_iter().find_map(|field| {
        let written = edge
            .field(field)
            .filter(|text| text.contains('?') || text.contains("switch"))?;
        match parse_expression(written)? {
            Expr::Joined { vals } if vals.iter().any(has_source) => {
                Some((written.to_string(), vals))
            }
            _ => None,
        }
    });
    let Some((written, mut sides)) = choice else {
        return vec![edge];
    };
    sides.retain(has_source);
    sides.dedup();
    let edges = sides.iter().map(|side| {
        let mut edge = edge.clone();
        for field in DestinationField::ALL {
            if edge.item.field(field) == Some(&written) {
                *edge.item.field_mut(field) = Some(source(side));
            }
        }
        edge
    });
    edges.collect()
}
