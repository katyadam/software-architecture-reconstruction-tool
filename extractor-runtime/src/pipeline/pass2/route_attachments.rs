//! Route facts -> which router is attached to which, across files.

use models::RouteFact;
use models::configuration::ServiceDescription;

use crate::pipeline::pass2::located_types::find_type;
use crate::pipeline::pass2::route_prefixes::{Resolver, scope_key};

impl<'a> Resolver<'a> {
    /// Fills `attach` and `own` from what the adapters found.
    pub(super) fn record(
        &mut self,
        facts: &'a [(usize, Vec<RouteFact>)],
        services: &[ServiceDescription],
    ) {
        for (i, file_facts) in facts {
            for fact in file_facts {
                self.record_fact(*i, fact, services);
            }
        }
    }

    fn record_fact(&mut self, i: usize, fact: &'a RouteFact, services: &[ServiceDescription]) {
        // Another file's router is one of its module level.
        let elsewhere = |file: usize, child: &str| (file, String::new(), child.to_string());
        let (child, scope, parent, prefix) = match fact {
            RouteFact::Attach {
                scope,
                parent,
                child,
                prefix,
            } => {
                let child = (i, scope_key(scope), child.clone());
                (Some(child), scope, parent, prefix)
            }
            RouteFact::AttachModule {
                scope,
                parent,
                paths,
                child,
                prefix,
            } => {
                let found = self.find_module(i, paths);
                (found.map(|f| elsewhere(f, child)), scope, parent, prefix)
            }
            RouteFact::AttachIn { .. } => return self.record_in(i, fact),
            RouteFact::AttachType {
                scope,
                parent,
                types,
                prefix,
            } => {
                let found = find_type(self.files, i, types, services);
                let child = found.map(|(f, child)| elsewhere(f, child));
                (child, scope, parent, prefix)
            }
            RouteFact::Own {
                scope,
                router,
                prefix,
            } => {
                let router = (i, scope_key(scope), router.clone());
                self.own.entry(router).or_default().push(prefix);
                return;
            }
        };
        if let Some(child) = child {
            let site = (i, scope_key(scope), parent.as_str(), prefix.as_str());
            self.attach.entry(child).or_default().push(site);
        }
    }

    fn record_in(&mut self, i: usize, fact: &'a RouteFact) {
        if let RouteFact::AttachIn {
            scope,
            parent,
            file_path,
            child_scope,
            child,
            prefix,
            call,
        } = fact
            && let Some(file) = self.by_path.get(file_path.as_str())
        {
            let child = (*file, scope_key(child_scope), child.clone());
            let site = (i, scope_key(scope), parent.as_str(), prefix.as_str());
            if let Some(call) = *call {
                let known = self.known_calls.entry((i, call)).or_default();
                known.push(child.clone());
            }
            // Which of the two counts depends on whether the child is a parameter.
            let passed = self.passed.entry(child.clone()).or_default();
            passed.push(site.clone());
            self.attach.entry(child).or_default().push(site);
        }
    }

    /// First of `paths` under the directory of `file`, then under each ancestor (D2).
    fn find_module(&self, file: usize, paths: &[String]) -> Option<usize> {
        let parent = |path: &'a str| path.rsplit_once('/').map(|(dir, _)| dir);
        let mut dir = parent(&self.files[file].file_path);
        loop {
            // A module never includes itself: keep walking up.
            let found = paths.iter().find_map(|path| {
                match dir {
                    Some(dir) => self.by_path.get(format!("{dir}/{path}").as_str()),
                    None => self.by_path.get(path.as_str()),
                }
                .filter(|found| **found != file)
            });
            if let Some(found) = found {
                return Some(*found);
            }
            dir = parent(dir?);
        }
    }
}
