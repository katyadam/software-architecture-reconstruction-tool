//! Binds the calls of methods where the class of the object says which one runs.

use models::ir::ast::Expr;
use statix::python::own_class::{OF_CLASS_CALL, ON_CLASS_CALL};

use super::{
    helper_calls::{Binder, call},
    helpers::{Helper, is_self},
    names::Class,
    overrides::{class_text, has_replaced},
    scope::Scope,
};

/// The helper that `call` in `scope` runs, if it is bound by class.
pub(super) fn run_for<'e>(call: &'e Expr, scope: &Scope<'_>) -> &'e Expr {
    let Expr::Call { name, args, .. } = call else {
        return call;
    };
    let runs = args.as_chunks().0;
    let own = scope.class.map(class_text);
    let run = match name.as_str() {
        OF_CLASS_CALL => runs.first(),
        ON_CLASS_CALL => runs.iter().find(|[class, _]| own.as_ref() == Some(class)),
        _ => None,
    };
    run.map_or(call, |[_, run]| run)
}

impl<'a> Binder<'a> {
    /// Like [`Binder::bound`]; with `K` as `receiver` it runs on `K`, not on the class of `self`.
    pub(super) fn bound_to_class(
        &mut self,
        helper: Helper<'a>,
        receiver: Option<&Expr>,
        args: &[Expr],
        scope: &Scope<'a>,
    ) -> Option<Expr> {
        let is_named = matches!(receiver, Some(Expr::Var(_) | Expr::Attr { .. }));
        let is_other = is_named && !is_self(receiver);
        let other = helper
            .class
            .filter(|class| is_other && has_replaced(*class));
        let bound = self.bound(helper, args, scope)?;
        Some(match other {
            Some(class) => call(OF_CLASS_CALL, vec![class_text(class), bound]),
            None => bound,
        })
    }

    /// The call of the helper that each of `classes` has.
    pub(super) fn on_class(
        &mut self,
        classes: Vec<(Class<'a>, Option<Helper<'a>>)>,
        args: &[Expr],
        scope: &Scope<'a>,
    ) -> Expr {
        self.is_changed = true;
        let own = self.own;
        let runs = classes.into_iter().flat_map(|(class, helper)| {
            self.own = Some(class);
            let bound = helper.and_then(|helper| self.bound(helper, args, scope));
            [class_text(class), bound.unwrap_or_default()]
        });
        let runs = runs.collect();
        self.own = own;
        call(ON_CLASS_CALL, runs)
    }
}
