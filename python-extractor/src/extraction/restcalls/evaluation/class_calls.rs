//! Binds the calls of methods where the class of the object says which one runs.

use models::ir::ast::Expr;
use statix::python::own_class::{OF_CLASS_CALL, ON_CLASS_CALL};

use super::{
    helper_calls::{Binder, call},
    helpers::Helper,
    names::{Class, is_same},
    overrides::{class_text, has_replaced},
    scope::Scope,
};

impl<'a> Binder<'a> {
    /// Like [`Binder::bound`]; `K.find()` runs on `K`, not on the class of `self`.
    pub(super) fn bound_to_class(
        &mut self,
        helper: Helper<'a>,
        args: &[Expr],
        scope: &Scope<'a>,
    ) -> Option<Expr> {
        let is_other =
            |c: &Class<'a>| has_replaced(*c) && !scope.class.is_some_and(|own| is_same(own, *c));
        let other = helper.class.filter(is_other);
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
