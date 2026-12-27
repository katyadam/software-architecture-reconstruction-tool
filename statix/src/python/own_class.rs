//! Calls on `self` of a method that a subclass replaces: the class of the object says which one runs.

use models::ir::ast::Expr;

use crate::{
    symbolic::{SymbolicEvaluator, leaves, one_of},
    visitor::Visitor,
};

/// Callee name of such a call. The arguments are each class and, after it, the call that runs for
/// its objects.
pub const ON_CLASS_CALL: &str = "$on_class";

/// Callee name of a call that runs on another class than `self`: that class, and the call.
pub const OF_CLASS_CALL: &str = "$of_class";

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
            let value = self.with_class(class, |this| this.visit_expr(call));
            values.push(value.map_or(Expr::Empty, |(_, value)| value));
        }
        one_of(values).unwrap_or_default()
    }

    /// The value of `call`, whose arguments still belong to `self`.
    pub(crate) fn visit_of_class(&mut self, class: &Expr, call: &Expr) -> Expr {
        let Expr::Call { name, args, .. } = call else {
            return Expr::Empty;
        };
        let Some(callable) = self.ctx.callables_map.get(name.as_str()) else {
            return Expr::Empty;
        };
        let (args, _) = self.visit_args(args);
        self.with_class(class, |this| {
            this.run_callee(name, name.clone(), callable, false, args).1
        })
    }

    /// What `run` gives with `class` as that of the object.
    fn with_class<T>(&mut self, class: &Expr, run: impl FnOnce(&mut Self) -> T) -> T {
        let class = (None, class.clone());
        let before = self.env.insert(OWN_CLASS.to_string(), class);
        let result = run(self);
        match before {
            Some(before) => drop(self.env.insert(OWN_CLASS.to_string(), before)),
            None => self.env.forget(OWN_CLASS),
        }
        result
    }
}
