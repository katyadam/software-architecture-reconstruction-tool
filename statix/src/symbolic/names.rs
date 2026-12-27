//! The variables of a method that is being evaluated.

use std::sync::LazyLock;

use models::ir::ast::Expr;

use super::{Env, VarType};

static NOTHING: LazyLock<Env> = LazyLock::new(Env::new);

/// Those from before the method and those that it set since. Each branch gets a copy, and only of
/// the latter: they are few, while a file can have hundreds of names.
#[derive(Clone)]
pub(crate) struct Names<'a> {
    before: &'a Env,
    set: Env,
}

impl<'a> Names<'a> {
    pub fn after(before: &'a Env) -> Self {
        Self {
            before,
            set: Env::new(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&(VarType, Expr)> {
        self.set.get(name).or_else(|| self.before.get(name))
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Returns the value from before.
    pub fn insert(&mut self, name: String, value: (VarType, Expr)) -> Option<(VarType, Expr)> {
        let old = self.before.get(&name);
        self.set.insert(name, value).or_else(|| old.cloned())
    }

    /// Gives a known `name` another value. `false` if there is none.
    pub fn change(&mut self, name: &str, value: Expr) -> bool {
        if let Some((_, old)) = self.set.get_mut(name) {
            *old = value;
            return true;
        }
        let Some((dtype, _)) = self.before.get(name) else {
            return false;
        };
        self.set.insert(name.to_string(), (dtype.clone(), value));
        true
    }

    /// Drops a name that the method set; one from before gets its old value.
    pub fn forget(&mut self, name: &str) {
        self.set.remove(name);
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &(VarType, Expr))> {
        let before = self.before.iter();
        let before = before.filter(|(name, _)| !self.set.contains_key(*name));
        before.chain(&self.set)
    }

    /// The names that the method set.
    pub fn set(&self) -> &Env {
        &self.set
    }

    pub fn into_set(self) -> Env {
        self.set
    }
}

impl From<Env> for Names<'_> {
    fn from(set: Env) -> Self {
        Self {
            before: &NOTHING,
            set,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_changes_only_what_it_sets() {
        let value = |text: &str| (Some("String".to_string()), Expr::Literal(text.to_string()));
        let before = Env::from([("a".to_string(), value("1")), ("b".to_string(), value("2"))]);
        let names = Names::after(&before);
        let mut branch = names.clone();
        assert!(branch.change("a", Expr::Literal("3".to_string())));
        assert!(!branch.change("c", Expr::Empty));
        assert_eq!(branch.insert("b".to_string(), value("4")), Some(value("2")));
        assert_eq!(
            (names.get("a"), branch.get("a")),
            (Some(&value("1")), Some(&value("3")))
        );
        assert_eq!(branch.iter().count(), 2);
        branch.forget("b");
        assert_eq!(branch.get("b"), Some(&value("2")));
        assert_eq!(
            branch.into_set(),
            Env::from([("a".to_string(), value("3"))])
        );
    }
}
