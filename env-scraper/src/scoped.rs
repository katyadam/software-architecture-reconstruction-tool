//! Scraped env entries that remember which directory they configure, so a
//! service reads its own value and not a same-named one of another service.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use models::configuration::ServiceDescription;
use models::interaction_kind::is_reflexive;
use models::ir::language::Language;

use crate::discovery::{EXAMPLE_PRIORITY, OPEN_PRIORITY};
use crate::kubernetes::{Deployed, Deployment};
use crate::merge::merge;
use crate::parsers::{EnvEntry, SourceKind};

/// Every scraped entry of a project, looked up per source file.
#[derive(Debug, Default)]
pub struct ScopedEnv {
    entries: Vec<EnvEntry>,
    merged: HashMap<String, String>,
    contested: HashSet<String>,
    deployment: Deployment,
}

/// How near an owner is to a file: directory depth, then how the entry came to own
/// it, then, for owners found by service name, how early the name appears in the path.
/// Higher is nearer.
pub type Nearness = (usize, Reverse<(Ownership, usize)>);

/// Best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ownership {
    /// Its directory, or one named like its compose service: directly below that, or
    /// the directory of the only configured service of that name.
    Directory,
    /// An env file elsewhere in the same configured service.
    Beside,
    /// Any directory further down, named like its compose service.
    Name,
}

/// An entry in scope of a file.
#[derive(Debug, Clone, Copy)]
pub struct OwnValue<'a> {
    pub name: &'a str,
    pub value: &'a str,
    pub nearness: Nearness,
    /// From an example or test file, or with an open variable.
    pub stands_in: bool,
}

impl ScopedEnv {
    pub fn scrape(root: &Path) -> Self {
        Self::new(crate::entries(root))
    }

    pub fn new(mut entries: Vec<EnvEntry>) -> Self {
        entries.retain(|e| e.priority > 0);
        let merged: HashMap<String, String> = merge(entries.clone())
            .entries
            .into_iter()
            .map(|e| (e.name, e.value))
            .collect();
        let contested = entries
            .iter()
            .filter(|e| merged[&e.name] != e.value)
            .map(|e| e.name.clone())
            .collect();
        Self {
            entries,
            merged,
            contested,
            deployment: Deployment::default(),
        }
    }

    /// Adds what the Kubernetes manifests under `root` set for `services`. Only
    /// `lookups` reads it: a deployed value is never a project-wide one.
    pub fn with_deployment(mut self, root: &Path, services: &[ServiceDescription]) -> Self {
        self.deployment = Deployment::read(root, services);
        self
    }

    pub fn deployment(&self) -> &Deployment {
        &self.deployment
    }

    /// Environment variables as code in `file` reads them; `None` for a variable that
    /// is set to an unknown value. The manifests decide, then the file's own scraped
    /// values. Values of other services are never used.
    pub fn lookups(&self, file: &str) -> HashMap<String, Option<String>> {
        let mut values: HashMap<String, Option<String>> = self
            .in_scope(file, false)
            .into_iter()
            .map(|own| (own.name.to_string(), Some(own.value.to_string())))
            .collect();
        for (name, deployed) in self.deployment.of_file(file) {
            match deployed {
                Deployed::Value(v) => {
                    values.insert(name.clone(), Some(v.clone()));
                }
                Deployed::Unknown => {
                    values.insert(name.clone(), None);
                }
                Deployed::Secret => {
                    values.entry(name.clone()).or_default();
                }
            }
        }
        values
    }

    /// Names whose value in `lookups` only counts where the code has no default. What a
    /// manifest sets is no such value.
    pub fn stand_ins(&self, file: &str) -> BTreeSet<&str> {
        let own = self.in_scope(file, false).into_iter();
        let mut names: BTreeSet<&str> = own.filter(|o| o.stands_in).map(|o| o.name).collect();
        names.retain(|name| !self.deployment.of_file(file).any(|(set, _)| set == name));
        names
    }

    /// Puts the scraped values below the user's `constants`: names the user set are
    /// dropped here, names with one value everywhere are added there. What is left
    /// contested must be looked up per file.
    pub fn layer_under(mut self, constants: &mut HashMap<String, String>) -> Self {
        self.entries.retain(|e| !constants.contains_key(&e.name));
        self.deployment.retain(|name| !constants.contains_key(name));
        let mut scoped = Self::new(self.entries);
        scoped.deployment = self.deployment;
        for (name, value) in &scoped.merged {
            if !scoped.contested.contains(name) {
                constants.insert(name.clone(), value.clone());
            }
        }
        scoped
    }

    pub fn contains(&self, name: &str) -> bool {
        self.merged.contains_key(name)
    }

    /// Number of distinct names.
    pub fn len(&self) -> usize {
        self.merged.len()
    }

    pub fn is_empty(&self) -> bool {
        self.merged.is_empty()
    }

    /// Names with several values, each with the one `file` should read.
    pub fn contested_for(&self, file: &str) -> HashMap<String, String> {
        if self.contested.is_empty() {
            return HashMap::new();
        }
        let mut values = self.for_file(file);
        values.retain(|name, _| self.contested.contains(name));
        values
    }

    /// Every name with the value `file` should read: its own, else the merged one.
    pub fn for_file(&self, file: &str) -> HashMap<String, String> {
        let mut values = self.merged.clone();
        for own in self.own(file) {
            values.insert(own.name.to_string(), own.value.to_string());
        }
        values
    }

    /// The entries in scope of `file`, one per name, nearest owner first, then by name.
    /// Env files beside the sources come by the directories they share with `file`.
    /// Example files come after all others, and before them addresses of the own machine.
    /// Empty values are templates to fill in and own nothing.
    /// Equal owners fall back to the merge rules: priority, then discovery order.
    pub fn own(&self, file: &str) -> Vec<OwnValue<'_>> {
        self.in_scope(file, true)
    }

    /// `own`; without `nearest`, env files beside the sources come in the same order for
    /// every file of a service, as its process has one environment.
    fn in_scope(&self, file: &str, nearest: bool) -> Vec<OwnValue<'_>> {
        let file = file.replace('\\', "/");
        let dirs: Vec<&str> = components(parent(&file));
        let service = self.deployment.service_dir(parent(&file));
        let named = service
            .map(components)
            .filter(|dir| dir.last().is_some_and(|n| self.deployment.is_sole_name(n)))
            .map(|dir| dir.len());
        let service_depth = service.map(|dir| components(dir).len());
        let mut in_scope: Vec<((Nearness, Reverse<usize>), &EnvEntry)> = self
            .entries
            .iter()
            .filter(|e| !e.value.is_empty())
            .filter_map(|e| {
                let beside = service.and_then(|service| self.beside(e, &dirs, service));
                let beside = beside.map(|(near, up)| (near, Reverse(if nearest { up } else { 0 })));
                let above = nearness(e, &dirs, named, service_depth).map(|near| (near, Reverse(0)));
                Some((above.max(beside)?, e))
            })
            .collect();
        in_scope.sort_by_key(|(near, e)| {
            let example = e.priority == EXAMPLE_PRIORITY;
            // On a developer's machine, not where the services run together.
            let local = e.kind == SourceKind::DotEnv && is_reflexive(&e.value, &[], &[]);
            (
                example,
                local,
                Reverse(*near),
                e.name.as_str(),
                Reverse(e.priority),
            )
        });
        let mut seen = HashSet::new();
        in_scope.retain(|(_, e)| seen.insert(e.name.as_str()));
        in_scope
            .into_iter()
            .map(|((nearness, _), e)| OwnValue {
                name: &e.name,
                value: &e.value,
                nearness,
                stands_in: stands_in(e),
            })
            .collect()
    }

    /// Nearness of an env file anywhere in the directory `service` to a file of that
    /// service in `dirs`, and the levels up to a directory they share. A nested service
    /// keeps its own. Values for tests, of example files and with an open variable are
    /// no better than what the code says without them.
    fn beside(&self, entry: &EnvEntry, dirs: &[&str], service: &str) -> Option<(Nearness, usize)> {
        if entry.service.is_some() || stands_in(entry) {
            return None;
        }
        let source = entry.source_path.replace('\\', "/");
        let (at, base) = (components(parent(&source)), components(service));
        let below = at.strip_prefix(base.as_slice())?;
        // Also `integration-test/`.
        let words = below.join("/").replace(['.', '-', '_'], "/");
        if Language::Unknown.is_test_below(&words)
            || self.deployment.service_dir(parent(&source)) != Some(service)
        {
            return None;
        }
        let shared = at.iter().zip(dirs).take_while(|(a, b)| a == b).count();
        let up = dirs.len() - shared;
        Some(((base.len(), Reverse((Ownership::Beside, 0))), up))
    }
}

/// Nearness of `entry` to a file in `dirs`. It configures its owner directory, or
/// a directory named like its compose service below that (below the compose file
/// for an image). A name may be as common as `app`, so a match by name counts as
/// one level below its base only: an env file in the service itself still wins. The
/// first `named` of `dirs` are a service directory whose name no other service has. A folder
/// below the first `service_depth` lies in a service: it is no other one that an image has.
fn nearness(
    entry: &EnvEntry,
    dirs: &[&str],
    named: Option<usize>,
    service_depth: Option<usize>,
) -> Option<Nearness> {
    let source = entry.source_path.replace('\\', "/");
    let owner = entry.owner_dir.as_ref().map(|dir| dir.replace('\\', "/"));
    let base = components(owner.as_deref().unwrap_or(parent(&source)));
    let below = dirs.strip_prefix(base.as_slice())?;
    entry
        .service
        .as_deref()
        .and_then(|service| {
            let own = named.filter(|depth| *depth > base.len() + 1 && dirs[depth - 1] == service);
            if let Some(depth) = own {
                return Some((depth, Reverse((Ownership::Directory, 1))));
            }
            let at = below.iter().position(|dir| *dir == service)?;
            if !entry.is_built && service_depth.is_some_and(|depth| base.len() + at >= depth) {
                return None;
            }
            let how = if at == 0 {
                Ownership::Directory
            } else {
                Ownership::Name
            };
            Some((base.len() + 1, Reverse((how, at))))
        })
        .or(owner
            .is_some()
            .then_some((base.len(), Reverse((Ownership::Directory, 0)))))
}

/// Whether the value of `entry` is no better than a default in the code.
fn stands_in(entry: &EnvEntry) -> bool {
    entry.priority <= OPEN_PRIORITY
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn components(dir: &str) -> Vec<&str> {
    dir.split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_from_memory;

    fn value(env: &ScopedEnv, file: &str, name: &str) -> String {
        env.for_file(file)[name].clone()
    }

    #[test]
    fn nearest_env_file_wins_and_others_fall_back() {
        let env = ScopedEnv::new(parse_from_memory(&[
            ("p/.env", "URL=root\nONE=1"),
            ("p/a/sample.env", "URL=a"),
            ("p/b/sample.env", "URL=b\nONLY_B=x"),
            ("p/e/sample.env", "URL="),
        ]));
        assert_eq!(value(&env, "p/e/s.py", "URL"), "root");
        assert_eq!(value(&env, "p/a/src/s.py", "URL"), "a");
        assert_eq!(value(&env, "p/b/src/s.py", "URL"), "b");
        assert_eq!(value(&env, "p/c/src/s.py", "URL"), "root");
        assert_eq!(value(&env, "p/a/src/s.py", "ONLY_B"), "x");
        // `ab` is not below `a`.
        assert_eq!(value(&env, "p/ab/s.py", "URL"), "root");
        assert_eq!(env.contested_for("p/a/s.py").len(), 1);
    }

    #[test]
    fn addresses_of_the_own_machine_come_after_others() {
        let compose =
            "services:\n  a:\n    build: ./a\n    environment:\n      - URL=http://b:80\n";
        let env = ScopedEnv::new(parse_from_memory(&[
            (
                "p/a/app.env",
                "URL=http://localhost:80\nONLY=http://localhost:81",
            ),
            ("p/docker-compose.yml", compose),
        ]));
        assert_eq!(value(&env, "p/a/s.py", "URL"), "http://b:80");
        assert_eq!(value(&env, "p/a/s.py", "ONLY"), "http://localhost:81");
    }

    #[test]
    fn compose_block_belongs_to_its_service() {
        let compose = "services:
  a:
    image: a
    environment: {URL: for-a}
  second:
    build: {context: ./b}
    environment: {URL: for-b}
  far:
    build: ../c
    environment: {URL: for-c}
  elsewhere:
    image: x
    environment: {URL: for-x}
";
        let env = ScopedEnv::new(parse_from_memory(&[("p/d/docker-compose.yml", compose)]));
        assert_eq!(value(&env, "p/d/a/s.py", "URL"), "for-a");
        assert_eq!(value(&env, "p/d/b/s.py", "URL"), "for-b");
        assert_eq!(value(&env, "p/c/s.py", "URL"), "for-c");
        assert!(env.own("p/z/s.py").is_empty());
    }

    #[test]
    fn common_service_name_does_not_claim_other_services() {
        let compose = "services:
  app:
    build: ./alpha
    environment: {URL: for-alpha}
  db:
    image: db
    environment: {URL: for-db}
";
        let env = ScopedEnv::new(parse_from_memory(&[
            ("p/docker-compose.yml", compose),
            ("p/beta/sample.env", "URL=for-beta"),
        ]));
        assert_eq!(value(&env, "p/alpha/app/s.py", "URL"), "for-alpha");
        assert_eq!(value(&env, "p/beta/app/s.py", "URL"), "for-beta");
        assert_eq!(value(&env, "p/beta/db/s.py", "URL"), "for-beta");
    }

    #[test]
    fn user_constants_stay_and_contested_names_are_not_shared() {
        let env = ScopedEnv::new(parse_from_memory(&[
            ("p/a/.env", "URL=x\nB=y\nC=1"),
            ("p/b/.env", "URL=z\nC=2"),
        ]));
        let mut constants = HashMap::from([("URL".to_string(), "mine".to_string())]);
        let env = env.layer_under(&mut constants);
        assert_eq!(constants["URL"], "mine");
        assert_eq!(constants["B"], "y");
        assert!(!constants.contains_key("C"));
        assert!(!env.contains("URL") && env.contains("B") && env.contains("C"));
    }

    /// `files` of a project at `root` (nothing is read from disk), with a service per base.
    fn configured(root: &str, bases: &[&str], files: &[(&str, &str)]) -> ScopedEnv {
        let services: Vec<_> = bases
            .iter()
            .map(|base| ServiceDescription {
                name: base.to_string(),
                base_dir_path: base.to_string(),
                ..Default::default()
            })
            .collect();
        ScopedEnv::new(parse_from_memory(files)).with_deployment(Path::new(root), &services)
    }

    #[test]
    fn env_file_beside_the_sources_belongs_to_the_service() {
        let env = configured(
            "p",
            &["a", "a-b", "z"],
            &[
                ("p/.env", "URL=root"),
                ("p/a/.env", "URL=a"),
                ("p/a-b/config/.env", "URL=a-b"),
                ("p/tools/config/.env", "URL=tools"),
                ("p/z/config/.env", "URL=z\nEMPTY="),
            ],
        );
        assert_eq!(value(&env, "p/z/src/s.py", "URL"), "z");
        assert_eq!(value(&env, "p/z/s.py", "URL"), "z");
        assert_eq!(value(&env, "p/a/src/s.py", "URL"), "a");
        assert_eq!(value(&env, "p/a-b/src/s.py", "URL"), "a-b");
        // Outside every service only the directories above a file count.
        assert_eq!(value(&env, "p/tools/src/s.py", "URL"), "root");
        assert_eq!(value(&env, "p/z-old/src/s.py", "URL"), "root");
        assert!(!env.lookups("p/z/src/s.py").contains_key("EMPTY"));
    }

    #[test]
    fn nearer_env_file_of_a_service_wins() {
        let env = configured(
            "p",
            &["z"],
            &[
                ("p/z/a/.env", "NEAR=far\nTIE=first\nTOP=beside"),
                ("p/z/b/.env", "TIE=second"),
                ("p/z/src/app/conf/.env", "NEAR=near\nTOP=beside"),
                ("p/z/.env", "TOP=service"),
            ],
        );
        let got = env.for_file("p/z/src/app/core/s.py");
        assert_eq!(got["NEAR"], "near");
        assert_eq!(got["TIE"], "first");
        assert_eq!(got["TOP"], "service");
        // One process, one environment.
        for file in ["p/z/src/app/core/s.py", "p/z/lib/s.py"] {
            assert_eq!(env.lookups(file)["NEAR"].as_deref(), Some("far"));
        }
    }

    #[test]
    fn test_example_and_open_values_do_not_count_beside_the_sources() {
        let files = [
            ("tests/z/src/test/resources/.env", "A=x"),
            ("tests/z/tests/.env", "B=x"),
            ("tests/z/config/.env.test", "D=x"),
            ("tests/z/config/integration-test.env", "E=x"),
            ("tests/z/config/.env.example", "F=x"),
            ("tests/z/config/dev.env", "G=http://${C}\nH=http://$C"),
            ("tests/z/config/.env", "C=pa$$@x"),
        ];
        let env = configured("tests", &["z"], &files);
        let got = env.lookups("tests/z/src/main/s.py");
        assert_eq!(got.into_keys().collect::<Vec<_>>(), ["C"]);
        assert!(env.lookups("tests/z/tests/s.py").contains_key("B"));
    }

    #[test]
    fn nested_service_and_the_outer_one_keep_their_files() {
        let env = configured(
            "p",
            &["z", "z/in"],
            &[
                ("p/z/.env", "URL=outer"),
                ("p/z/config/.env", "URL=beside\nOUTER=x"),
                ("p/z/in/config/.env", "URL=inner\nINNER=x"),
            ],
        );
        let inner = env.lookups("p/z/in/src/s.py");
        assert_eq!(inner["URL"].as_deref(), Some("inner"));
        assert!(!inner.contains_key("OUTER"));
        let outer = env.lookups("p/z/src/s.py");
        assert_eq!(outer["URL"].as_deref(), Some("outer"));
        assert!(outer.contains_key("OUTER") && !outer.contains_key("INNER"));
    }

    #[test]
    fn compose_block_beside_the_sources_is_not_shared() {
        let compose = |name: &str| {
            format!("services:\n  {name}:\n    image: x\n    environment: {{URL: compose}}\n")
        };
        let (db, app, z) = (compose("db"), compose("app"), compose("z"));
        let own = ("p/z/config/.env", "URL=own");
        for (path, text, want) in [
            ("p/z/deploy/docker-compose.yml", &db, "own"),
            // A common name inside the service.
            ("p/docker-compose.yml", &app, "own"),
            ("p/docker-compose.yml", &z, "compose"),
        ] {
            let env = configured("p", &["z"], &[(path, text), own]);
            assert_eq!(value(&env, "p/z/app/s.py", "URL"), want, "{path} {text}");
        }
        // Two services called `z`: the block says nothing about either.
        for (bases, want) in [
            (&["s/z"][..], "compose"),
            (&["z/s/z"], "compose"),
            (&["s/z", "t/z"][..], "own"),
        ] {
            let files = [
                ("p/docker-compose.yml", &*z),
                (&*format!("p/{}/config/.env", bases[0]), "URL=own"),
            ];
            let env = configured("p", bases, &files);
            let file = format!("p/{}/src/s.py", bases[0]);
            assert_eq!(value(&env, &file, "URL"), want, "{bases:?}");
        }
    }

    #[test]
    fn service_directories_lie_below_the_project_root() {
        let files = [
            ("/z/repo/tools/.env", "URL=tools"),
            ("/z/repo/z/config/.env", "URL=z"),
        ];
        for root in ["/z/repo", "/z/repo/"] {
            let env = configured(root, &["z"], &files);
            assert!(env.own("/z/repo/lib/s.py").is_empty());
            assert_eq!(value(&env, "/z/repo/z/src/s.py", "URL"), "z");
        }
        // The whole project, and a base that starts above the root.
        for base in [".", "repo/z"] {
            let env = configured("/z/repo", &[base], &files[1..]);
            assert_eq!(env.own("/z/repo/z/src/s.py").len(), 1, "{base}");
        }
        let env = configured(".", &["./z"], &[("./lib/z/config/.env", "URL=z")]);
        assert!(env.own("./lib/z/src/s.py").is_empty());
    }

    #[test]
    fn example_file_is_the_last_source() {
        let env = ScopedEnv::new(parse_from_memory(&[
            ("p/.env", "URL=root"),
            ("p/a/.env.example", "URL=example\nONLY=x"),
        ]));
        let got = env.lookups("p/a/s.py");
        assert_eq!(got["URL"].as_deref(), Some("root"));
        assert_eq!(got["ONLY"].as_deref(), Some("x"));
    }

    #[test]
    fn example_test_and_open_values_only_stand_in() {
        let env = configured(
            "p",
            &["z", "a"],
            &[
                ("p/z/.env", "OPEN=http://${H}\nREAL=x\nBOTH=x"),
                ("p/z/.env.example", "EXAMPLE=x\nBOTH=y"),
                ("p/z/test.env", "TEST=x"),
                ("p/a/.env", "TEST=x"),
            ],
        );
        let names = env.stand_ins("p/z/src/s.py");
        assert_eq!(names, BTreeSet::from(["EXAMPLE", "OPEN", "TEST"]));
        assert!(env.stand_ins("p/a/src/s.py").is_empty());
        assert_eq!(env.lookups("p/z/s.py")["BOTH"].as_deref(), Some("x"));
    }

    #[test]
    fn folder_in_a_service_is_no_compose_service() {
        let block = |service: &str| {
            format!("services:\n  db:\n    {service}\n    environment: {{URL: compose}}\n")
        };
        let own = ("p/z/.env", "URL=own");
        for (path, service, want) in [
            ("p/z/docker-compose.yml", "image: db", "own"),
            ("p/docker-compose.yml", "image: db", "own"),
            ("p/z/docker-compose.yml", "build: ./src/db", "compose"),
            ("p/z/docker-compose.yml", "build: '${DIR}/db'", "compose"),
        ] {
            let env = configured("p", &["z"], &[(path, &block(service)), own]);
            assert_eq!(value(&env, "p/z/src/db/s.py", "URL"), want, "{path}");
            assert_eq!(value(&env, "p/z/src/s.py", "URL"), "own", "{path}");
        }
        let files = [("p/docker-compose.yml", &*block("image: db"))];
        let env = configured("p", &["z/db"], &files);
        assert_eq!(value(&env, "p/z/db/s.py", "URL"), "compose");
    }

    #[test]
    fn deployed_value_wins_and_a_secret_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write(
            "d.yaml",
            "kind: Pod
metadata: {name: a}
spec:
  containers:
    - name: a
      env:
        - {name: URL, value: deployed}
        - {name: KEY, valueFrom: {secretKeyRef: {name: s, key: k}}}
        - {name: NONE, valueFrom: {secretKeyRef: {name: s, key: k}}}
",
        );
        write(".env", "URL=local\nKEY=k");
        let service = ServiceDescription {
            name: "a".into(),
            base_dir_path: "a".into(),
            ..Default::default()
        };
        let env = ScopedEnv::scrape(dir.path()).with_deployment(dir.path(), &[service]);
        let got = env.lookups(&dir.path().join("a/s.py").to_string_lossy());
        assert_eq!(got["URL"].as_deref(), Some("deployed"));
        assert_eq!(got["KEY"].as_deref(), Some("k"));
        assert_eq!(got["NONE"], None);
        let mut user = HashMap::from([("URL".to_string(), "mine".to_string())]);
        let got = env.layer_under(&mut user).lookups("a/s.py");
        assert!(!got.contains_key("URL"));
    }
}
