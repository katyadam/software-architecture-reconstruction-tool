//! The values that names can have at one place of a function: one path for each way there (#270).

use std::collections::{BTreeSet, HashMap, HashSet};

use statix::strings::unquote;

use crate::extraction::package_constants::{is_table, names_in};

/// Most paths of one place. The oldest go first, the latest has the values without branches.
const MAX_PATHS: usize = 8;
/// Most elements of a list that are followed, or pairs of nested lists; those of more are unknown.
pub(super) const MAX_ELEMENTS: usize = 32;

/// Names with the values that one element of a loop gives them, in source form.
pub(super) type Element = Vec<(String, String)>;

#[derive(Clone, Default, PartialEq)]
pub(super) struct Path {
    /// Values in source form.
    pub(super) scope: HashMap<String, String>,
    /// For each open block the values that names had before it declared them.
    hidden: Vec<Vec<(String, Option<String>)>>,
    /// The element that each loop around has here, after the number of blocks around its body.
    elements: Vec<(usize, Element)>,
}

impl Path {
    /// `name` is another variable until the end of the block.
    pub(super) fn declare(&mut self, name: String, value: String) {
        let before = self.scope.insert(name.clone(), value);
        if let Some(block) = self.hidden.last_mut() {
            block.push((name, before));
        }
    }

    /// Did a block declare `name` since `depth` were open?
    pub(super) fn is_new_since(&self, depth: usize, name: &str) -> bool {
        let mut names = self.hidden.iter().skip(depth).flatten();
        names.any(|(own, _)| own == name)
    }

    /// Makes local lists with `name` in an element unknown: it has another value now.
    pub(super) fn forget_tables_with(&mut self, name: &str) {
        for (table, _) in self.hidden.iter().flatten() {
            if let Some(value) = self.scope.get_mut(table)
                && is_table(value)
                && names_in(value).any(|own| own == name)
            {
                value.clone_from(table);
            }
        }
    }

    /// Ends blocks until `depth` are open.
    fn close(&mut self, depth: usize) {
        for (name, value) in self.hidden.drain(depth..).rev().flat_map(rev) {
            match value {
                Some(value) => self.scope.insert(name, value),
                None => self.scope.remove(&name),
            };
        }
        self.elements.retain(|(own, _)| *own <= depth);
    }
}

fn rev<T>(items: Vec<T>) -> impl Iterator<Item = T> {
    items.into_iter().rev()
}

/// A statement with branches.
struct Fork {
    node: usize,
    is_loop: bool,
    /// The number of blocks around it.
    depth: usize,
    before: Paths,
    /// The ends of its branches.
    done: Vec<Path>,
    /// What goes to the next `case`, by `fallthrough`, or to the next run of a loop.
    next: Vec<Path>,
}

#[derive(Clone, Copy)]
pub(super) enum To {
    Behind,
    NextBody,
}

#[derive(Clone)]
struct Paths {
    all: Vec<Path>,
    /// Control does not get here: the code still has the values from before.
    is_dead: bool,
}

pub(super) struct Values {
    now: Paths,
    forks: Vec<Fork>,
}

impl Values {
    pub(super) fn new(scope: HashMap<String, String>) -> Self {
        let path = Path {
            scope,
            ..Path::default()
        };
        let now = Paths {
            all: vec![path],
            is_dead: false,
        };
        Self {
            now,
            forks: Vec::new(),
        }
    }

    pub(super) fn paths(&self) -> &[Path] {
        &self.now.all
    }

    pub(super) fn paths_mut(&mut self) -> &mut [Path] {
        &mut self.now.all
    }

    /// Goes on with one path for each of the `elements` that the loop here has in a path, if they
    /// are known and not too many.
    pub(super) fn split(&mut self, elements: impl Fn(&Path) -> Option<Vec<Element>>) {
        let each: Vec<_> = self.now.all.iter().map(elements).collect();
        let pairs = self.now.all.iter().zip(&each);
        let pairs = pairs.flat_map(|(path, e)| e.iter().flatten().map(|e| (&path.elements, e)));
        if pairs.collect::<HashSet<_>>().len() > MAX_ELEMENTS {
            return;
        }
        let mut all = Vec::new();
        for (path, elements) in std::mem::take(&mut self.now.all).into_iter().zip(each) {
            let Some(elements) = elements else {
                all.push(path);
                continue;
            };
            for element in elements {
                let mut path = path.clone();
                path.scope.extend(element.iter().cloned());
                path.elements.push((path.hidden.len(), element));
                all.push(path);
            }
        }
        self.now.all = by_element(all, latest);
    }

    /// Is this place in a loop, and `name` a variable from outside of it?
    pub(super) fn is_from_outside_loop(&self, name: &str) -> bool {
        let fork = self.forks.iter().rfind(|fork| fork.is_loop);
        fork.zip(self.now.all.first()).is_some_and(|(fork, now)| {
            // The block of the statement itself has the variable of `range`.
            !now.is_new_since(fork.depth.saturating_sub(1), name)
        })
    }

    pub(super) fn open(&mut self) {
        for path in &mut self.now.all {
            path.hidden.push(Vec::new());
        }
    }

    pub(super) fn close(&mut self) {
        let is_loop =
            |p: &Path| matches!(p.elements.last(), Some((at, _)) if *at == p.hidden.len());
        let is_end_of_loop = self.now.all.iter().any(is_loop);
        for path in &mut self.now.all {
            path.close(path.hidden.len().saturating_sub(1));
        }
        if is_end_of_loop {
            self.now.all = latest(std::mem::take(&mut self.now.all), 2 * MAX_ELEMENTS);
        }
    }

    pub(super) fn fork(&mut self, node: usize, is_loop: bool) {
        self.forks.push(Fork {
            node,
            is_loop,
            depth: self.now.all.first().map_or(0, |path| path.hidden.len()),
            before: self.now.clone(),
            done: Vec::new(),
            next: Vec::new(),
        });
    }

    pub(super) fn begin_branch(&mut self) {
        if let Some(fork) = self.forks.last_mut() {
            self.now = fork.before.clone();
            self.now.all.append(&mut fork.next);
        }
    }

    pub(super) fn end_branch(&mut self, to: To) {
        if let Some(fork) = self.forks.last_mut().filter(|_| !self.now.is_dead) {
            match to {
                To::Behind => fork.done.append(&mut self.now.all),
                To::NextBody => fork.next.append(&mut self.now.all),
            }
        }
    }

    /// Begins the next run of a loop, if the first one changed a text.
    pub(super) fn begin_next_run(&mut self) -> bool {
        let Some(fork) = self.forks.last_mut().filter(|fork| !fork.next.is_empty()) else {
            return false;
        };
        for path in &mut fork.next {
            // The next run does not go on with a changed element.
            let own = path.elements.iter().filter(|(at, _)| *at == fork.depth);
            path.scope
                .extend(own.flat_map(|(_, element)| element.clone()));
        }
        // The values from before are the latest here: unknown ones of the run do not count.
        let first = fork.before.all.iter().cloned();
        let all = by_element(fork.next.iter().cloned().chain(first).collect(), merged);
        let is_changed = all != fork.before.all;
        if is_changed {
            self.now = Paths {
                all,
                is_dead: false,
            };
        }
        is_changed
    }

    /// Goes on behind the branches; `is_exhaustive`: one of them ran.
    pub(super) fn join(&mut self, is_exhaustive: bool) {
        let Some(fork) = self.forks.pop() else {
            return;
        };
        let mut all = fork.done;
        all.extend(fork.next);
        if !is_exhaustive {
            all.splice(0..0, fork.before.all.iter().cloned());
        }
        self.now = match all.is_empty() || fork.before.is_dead {
            true => Paths {
                is_dead: true,
                ..fork.before
            },
            false => Paths {
                all: by_element(all, merged),
                is_dead: false,
            },
        };
    }

    pub(super) fn has_forks(&self) -> bool {
        !self.forks.is_empty()
    }

    /// Control goes from here behind the statement `target`, if any, or to its next body.
    /// `branching`: the nearest statement with branches around this place.
    pub(super) fn leave(&mut self, target: Option<usize>, to: To, branching: Option<usize>) {
        let at = self.forks.iter().rposition(|f| Some(f.node) == target);
        if let Some(fork) = at.map(|at| &mut self.forks[at])
            && !self.now.is_dead
        {
            let paths = outside(&self.now.all, fork.depth);
            match to {
                To::Behind => fork.done.extend(paths),
                To::NextBody => fork.next.extend(paths),
            }
        }
        // A branch that was not copied assigns nothing: the code after it has the same values.
        let is_copied = self.forks.last().is_some_and(|f| Some(f.node) == branching);
        self.now.is_dead |= is_copied;
    }
}

fn outside(paths: &[Path], depth: usize) -> Vec<Path> {
    let mut paths = paths.to_vec();
    paths.iter_mut().for_each(|path| path.close(depth));
    paths
}

/// The paths that `choose` takes from those of each element, which get the most of them there.
fn by_element(paths: Vec<Path>, choose: fn(Vec<Path>, usize) -> Vec<Path>) -> Vec<Path> {
    let mut groups: Vec<Vec<Path>> = Vec::new();
    for path in paths {
        match groups.iter_mut().find(|g| g[0].elements == path.elements) {
            Some(group) => group.push(path),
            None => groups.push(vec![path]),
        }
    }
    let max = MAX_PATHS.min(2 * MAX_ELEMENTS / groups.len().max(1));
    let groups = groups.into_iter();
    groups.flat_map(|group| choose(group, max)).collect()
}

/// `paths`, each once. Those that differ only in values that do not count are one path.
fn merged(mut paths: Vec<Path>, max: usize) -> Vec<Path> {
    let different: BTreeSet<String> = {
        let of = |name: &String| paths.iter().map(|p| p.scope.get(name)).collect::<Vec<_>>();
        let names = paths.iter().flat_map(|path| path.scope.keys());
        let is_different = |name: &&String| of(name).windows(2).any(|pair| pair[0] != pair[1]);
        names.filter(is_different).cloned().collect()
    };
    for name in &different {
        let values = || paths.iter().rev().filter_map(|path| path.scope.get(name));
        let latest = values().find(|value| !value.is_empty() && *value != name);
        let Some(latest) = latest.or_else(|| values().next()).cloned() else {
            continue;
        };
        // A text before a value of the environment is only its default.
        let is_default = reads_env(&latest);
        for path in &mut paths {
            let value = path.scope.get(name);
            if !value.is_some_and(|v| is_start(v, &latest) || is_start(&latest, v))
                && (is_default || !value.is_some_and(|value| is_text(value)))
            {
                path.scope.insert(name.clone(), latest.clone());
            }
        }
    }
    latest(paths, max)
}

/// The last `max` of `paths`, each once.
fn latest(paths: Vec<Path>, max: usize) -> Vec<Path> {
    let mut found: Vec<Path> = Vec::new();
    for path in paths.into_iter().rev() {
        if found.len() < max && !found.contains(&path) {
            found.push(path);
        }
    }
    found.reverse();
    found
}

/// Is `text` made of `start` by an append, as `url/items` of `url`? Not `user.URL` of `u`.
fn is_start(start: &str, text: &str) -> bool {
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    let rest = text.strip_prefix(start).filter(|_| !start.is_empty());
    rest.is_some_and(|rest| !rest.starts_with(is_name))
}

/// A known text that is not empty, a URL with unknown parts, or a list.
fn is_text(value: &str) -> bool {
    let is_url = ["http://", "https://"].iter().any(|s| value.starts_with(s));
    is_url || is_table(value) || unquote(value).is_some_and(|text| !text.is_empty())
}

/// Does `value` start with a variable of the environment? `os.Getenv("X")` has the value `X`.
fn reads_env(value: &str) -> bool {
    if unquote(value).is_some() {
        return false;
    }
    let host = value.split_once("://").map_or(value, |(_, host)| host);
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let name = host.split(|c| !is_name(c)).next().unwrap_or_default();
    value.contains("LookupEnv(")
        || name.starts_with(|c: char| c.is_ascii_uppercase())
            && !name.contains(|c: char| c.is_ascii_lowercase())
}
