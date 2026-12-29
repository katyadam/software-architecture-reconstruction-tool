//! The class of a field that gets its object from outside, `self.t = t` for a parameter `t: T`.
//! Others can hold the same object, also without a known class.

use models::ir::{ast::Expr, project::TypedFileRecord};
use statix::or_value::OR_CALL;

use super::{
    makings::collect_bindings,
    names::{Class, Names, is_same},
    object_values::definitions,
    scope::Scope,
};
use crate::extraction::entities::{
    attributes::{ALL_ATTRIBUTES, rebound},
    settings::annotated_class,
};

impl<'a> Names<'a> {
    /// That of `attribute`, `self.x`, of an object of `class`. For one that [`Names::class_in`] does
    /// not know.
    pub fn class_given_to(&self, class: Class<'a>, attribute: &str) -> Option<Class<'a>> {
        let id = (std::ptr::from_ref(class.0), class.1);
        let key = (id, attribute.to_string());
        if let Some(known) = self.given.borrow().get(&key) {
            return *known;
        }
        let found = self.find_class_given_to(class, attribute);
        self.given.borrow_mut().insert(key, found);
        found
    }

    fn find_class_given_to(&self, class: Class<'a>, attribute: &str) -> Option<Class<'a>> {
        let all = [
            &self.lineage(class)[..],
            &self.subclasses(class, self.files),
        ]
        .concat();
        let field = attribute.strip_prefix("self.")?;
        let is_unread = |(file, class): &Class| {
            let declared = &file.declared_types.classes[*class];
            let is_set = |name| declared.unread.contains(name);
            is_set(field) || is_set(ALL_ATTRIBUTES) || declared.properties.contains_key(field)
        };
        let mut set = Vec::new();
        for (file, method) in definitions(&all) {
            let mut bound = Vec::new();
            collect_bindings(&method.ast.statements, 0, &mut bound);
            let values = bound.iter().filter(|(name, ..)| *name == attribute);
            set.extend(values.map(|(_, value, _)| (file, method, *value, bound.clone())));
        }
        let [(file, method, Some(value), bound)] = &set[..] else {
            return None;
        };
        let mut parameters = method.metadata.parameters.iter();
        let is_given = |side: &Expr, name: &str| matches!(side, Expr::Var(var) if var == name);
        let given = parameters.find(|p| is_given(&sides(value)[0], &p.name))?;
        let class = self.class_in_annotation(file, given.datatype.as_deref()?)?;
        let set = bound.iter().filter(|(name, ..)| *name == given.name);
        let set = set.map(|(_, value, _)| *value).chain([Some(*value)]);
        let scope = Scope::inside(file, &method.metadata.hash);
        let is_kept = |side: &Expr| {
            let made = || self.class_made_by(&scope, side);
            is_given(side, &given.name) || made().is_some_and(|made| is_same(made, class))
        };
        let mut set = set.map(|value| value.is_some_and(|value| sides(value).iter().all(is_kept)));
        let is_rebound = file.declared_types.assigned.contains(&rebound(&given.name));
        (set.all(|is_kept| is_kept) && !is_rebound && !all.iter().any(is_unread)).then_some(class)
    }

    /// `T` of `T`, `"T"`, `T | None` and `Optional[T]`.
    fn class_in_annotation(&self, file: &'a TypedFileRecord, text: &str) -> Option<Class<'a>> {
        let text = text.replace(['"', '\''], "");
        let mut sides = text
            .split('|')
            .map(str::trim)
            .filter(|side| *side != "None");
        let side = sides.next().filter(|_| sides.next().is_none())?;
        self.class(file, annotated_class(side).unwrap_or(side))
    }
}

/// `t` and `T()` of `t or T()`.
fn sides(value: &Expr) -> &[Expr] {
    match value {
        Expr::Call { name, args, .. } if name == OR_CALL && !args.is_empty() => args,
        value => std::slice::from_ref(value),
    }
}
