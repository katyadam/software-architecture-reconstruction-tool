//! Results of functions that can run each other, each found once.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    hash::Hash,
};

/// By key; `None` while the result is being found.
pub(super) struct Results<K, V> {
    known: RefCell<HashMap<K, Option<V>>>,
    /// Those that were found on the way to the first one that is being found.
    nested: RefCell<Vec<K>>,
    depth: Cell<usize>,
    is_cut: Cell<bool>,
}

impl<K, V> Default for Results<K, V> {
    fn default() -> Self {
        Self {
            known: RefCell::default(),
            nested: RefCell::default(),
            depth: Cell::default(),
            is_cut: Cell::default(),
        }
    }
}

impl<K: Clone + Eq + Hash, V: Clone> Results<K, V> {
    /// What `find` gives for `key`; `None` if that needs itself. `keep`: is it the same next time?
    pub fn find(&self, key: K, keep: bool, find: impl FnOnce() -> V) -> Option<V> {
        if let Some(known) = self.known.borrow().get(&key) {
            self.is_cut.set(self.is_cut.get() || known.is_none());
            return known.clone();
        }
        self.known.borrow_mut().insert(key.clone(), None);
        self.depth.set(self.depth.get() + 1);
        let found = find();
        self.depth.set(self.depth.get() - 1);
        let mut known = self.known.borrow_mut();
        let mut nested = self.nested.borrow_mut();
        if keep {
            known.insert(key.clone(), Some(found.clone()));
        } else {
            known.remove(&key);
        }
        if self.depth.get() > 0 {
            nested.push(key);
        } else {
            // Something was missing from the others, but not from the first one.
            for key in nested.drain(..).filter(|_| self.is_cut.get()) {
                known.remove(&key);
            }
            self.is_cut.set(false);
        }
        Some(found)
    }

    /// What is being found lacks something.
    pub fn cut(&self) {
        self.is_cut.set(self.depth.get() > 0);
    }

    pub fn is_cut(&self) -> bool {
        self.is_cut.get()
    }
}
