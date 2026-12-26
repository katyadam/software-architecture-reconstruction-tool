//! Calls on `self` of a method that a subclass replaces: the class of the object says which one runs.

use models::ir::ast::Expr;

use crate::{
    symbolic::{SymbolicEvaluator, leaves, one_of},
    visitor::Visitor,
};

/// Callee name of such a call. The arguments are each class and, after it, the call that runs for
/// its objects.
pub const ON_CLASS_CALL: &str = "$on_class";

/// The class of the object `self`, where that matters; no source name is like this.
pub const OWN_CLASS: &str = "self.$class";

impl SymbolicEvaluator<'_> {
    /// The value for the class of the object, or one of those of all classes if it is not known.
    pub(crate) fn visit_on_class(&mut self, args: &[Expr]) -> Expr {
        let own = self.env.get(OWN_CLASS).cloned();
        let mut values = Vec::new();
        for [class, call] in args.as_chunks().0 {
            let is_own = |(_, own): &(_, Expr)| leaves(own).contains(&class);
            if !own.as_ref().is_none_or(is_own) {
                continue;
            }
            // What the method calls belongs to the same class.
            self.env
                .insert(OWN_CLASS.to_string(), (None, class.clone()));
            let value = self.visit_expr(call);
            values.push(value.map_or(Expr::Empty, |(_, value)| value));
        }
        match own {
            Some(own) => self.env.insert(OWN_CLASS.to_string(), own),
            None => self.env.remove(OWN_CLASS),
        };
        one_of(values).unwrap_or_default()
    }
}
