use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
};

use log::warn;
use models::{
    Parameter, RouteFact, Scope,
    configuration::ServiceDescription,
    endpoints::PrefixExpr,
    ir::{
        language::Language,
        project::{ImportGraph, TypedFileRecord},
    },
};

use crate::pipeline::pass2::located_types::find_type;

/// Max call/attach chain followed per endpoint.
const MAX_DEPTH: usize = 8;
/// Max chains kept per router; non-literal prefixes do not collapse before pass 3.
// ponytail: smallest chains kept, wider routers lose mounts; raise if a real project hits the warning.
const MAX_CHAINS: usize = 256;
/// Max `prefixes` calls per endpoint (D5); the walk is fan-in^depth.
// ponytail: walk stops at the budget, keeping chains found so far; memoize per router if real projects hit it.
const MAX_STEPS: usize = 100_000;

/// Record on every endpoint the unevaluated prefix chains of its router.
pub fn resolve_route_prefixes(
    files: &mut [TypedFileRecord],
    import_graph: &ImportGraph,
    services: &[ServiceDescription],
) {
    let facts: Vec<(usize, Vec<RouteFact>)> = files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let mut facts = file.route_facts.clone();
            facts.extend(facts_for(file));
            (i, facts)
        })
        .filter(|(_, facts)| !facts.is_empty())
        .collect();
    resolve_with_facts(files, &facts, import_graph, services);
}

/// Per-language route fact adapters.
fn facts_for(file: &TypedFileRecord) -> Vec<RouteFact> {
    match file.language {
        Language::Python => python_extractor::extraction::route_facts::route_facts(file),
        Language::Go => go_extractor::extraction::route_facts::route_facts(file),
        _ => vec![],
    }
}

/// Bare function name: extractors may store `name(params) -> ret`
/// or a Go signature `func (r *R) name[T any](params) ret`.
fn bare(name: &str) -> &str {
    let name = name.trim();
    let Some(go) = name.strip_prefix("func ") else {
        return name.split('(').next().unwrap_or(name).trim();
    };
    let go = go.trim_start();
    let go = match go.strip_prefix('(') {
        Some(receiver) => receiver.split_once(')').map_or(go, |(_, rest)| rest),
        None => go,
    };
    go.split(['(', '[']).next().unwrap_or(go).trim()
}

/// Scope key: bare function/class name, `""` for module level.
fn scope_key(scope: &Scope) -> String {
    match scope {
        Scope::Global => String::new(),
        Scope::Function(name) | Scope::Class(name) => bare(name).to_string(),
    }
}

/// A call site: caller file, caller scope key, call arguments.
struct Site<'a> {
    file: usize,
    scope: String,
    args: &'a [models::Argument],
    /// Source text per argument, index-aligned with `args`.
    raw: &'a [String],
}

/// `(file, scope key, variable)`.
type VarKey = (usize, String, String);

/// Prefix chains, outermost first; an empty chain is a root router.
type Prefixes = BTreeSet<Vec<PrefixExpr>>;

/// Add `chains`, keeping the first `MAX_CHAINS` in set order.
fn merge(set: &mut Prefixes, chains: impl IntoIterator<Item = Vec<PrefixExpr>>) {
    for chain in chains {
        set.insert(chain);
        if set.len() > MAX_CHAINS {
            set.pop_last();
        }
    }
}

struct Resolver<'a> {
    files: &'a [TypedFileRecord],
    graph: &'a ImportGraph,
    by_path: BTreeMap<&'a str, usize>,
    /// `(file, scope, child)` -> `(parent's file, parent's scope, parent, prefix)`.
    attach: BTreeMap<VarKey, Vec<(usize, String, &'a str, &'a str)>>,
    /// `(file, scope, router)` -> own prefixes.
    own: BTreeMap<VarKey, Vec<&'a str>>,
    /// Callee last name segment -> call sites.
    calls: BTreeMap<&'a str, Vec<Site<'a>>>,
    /// Callable bare name -> `(file, parameters)`.
    callables: BTreeMap<&'a str, Vec<(usize, &'a [Parameter])>>,
    /// `prefixes` calls for the current endpoint.
    steps: Cell<usize>,
}

impl<'a> Resolver<'a> {
    fn new(
        files: &'a [TypedFileRecord],
        facts: &'a [(usize, Vec<RouteFact>)],
        graph: &'a ImportGraph,
        services: &[ServiceDescription],
    ) -> Self {
        let mut r = Resolver {
            files,
            graph,
            by_path: BTreeMap::new(),
            attach: BTreeMap::new(),
            own: BTreeMap::new(),
            calls: BTreeMap::new(),
            callables: BTreeMap::new(),
            steps: Cell::new(0),
        };
        for (i, file) in files.iter().enumerate() {
            r.by_path.insert(&file.file_path, i);
            for c in &file.callables {
                let c = &c.metadata;
                r.callables
                    .entry(bare(&c.name))
                    .or_default()
                    .push((i, &c.parameters));
            }
            for call in &file.call_statements {
                let c = &call.metadata;
                let callee = bare(c.function_name.rsplit('.').next().unwrap_or_default());
                r.calls.entry(callee).or_default().push(Site {
                    file: i,
                    scope: c
                        .enclosing_function_name
                        .as_deref()
                        .map(bare)
                        .unwrap_or_default()
                        .to_string(),
                    args: &c.arguments,
                    raw: &call.raw_arguments,
                });
            }
        }
        for (i, file_facts) in facts {
            for fact in file_facts {
                match fact {
                    RouteFact::Attach {
                        scope,
                        parent,
                        child,
                        prefix,
                    } => r
                        .attach
                        .entry((*i, scope_key(scope), child.clone()))
                        .or_default()
                        .push((*i, scope_key(scope), parent.as_str(), prefix.as_str())),
                    RouteFact::AttachModule {
                        scope,
                        parent,
                        paths,
                        child,
                        prefix,
                    } => {
                        if let Some(found) = r.find_module(*i, paths) {
                            r.attach
                                .entry((found, String::new(), child.clone()))
                                .or_default()
                                .push((*i, scope_key(scope), parent.as_str(), prefix.as_str()));
                        }
                    }
                    RouteFact::AttachType {
                        scope,
                        parent,
                        types,
                        prefix,
                    } => {
                        if let Some((found, child)) = find_type(files, *i, types, services) {
                            r.attach
                                .entry((found, String::new(), child.to_string()))
                                .or_default()
                                .push((*i, scope_key(scope), parent.as_str(), prefix.as_str()));
                        }
                    }
                    RouteFact::Own {
                        scope,
                        router,
                        prefix,
                    } => r
                        .own
                        .entry((*i, scope_key(scope), router.clone()))
                        .or_default()
                        .push(prefix.as_str()),
                }
            }
        }
        r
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

    /// Facts for `var` in `scope`, falling back to module level.
    fn scoped<'m, T>(
        map: &'m BTreeMap<VarKey, Vec<T>>,
        file: usize,
        scope: &str,
        var: &str,
    ) -> &'m [T] {
        [scope, ""]
            .into_iter()
            .find_map(|s| map.get(&(file, s.to_string(), var.to_string())))
            .map_or(&[], Vec::as_slice)
    }

    /// Files whose callable `name` a call in `file` reaches (D5).
    fn callee_files(&self, file: usize, name: &str) -> BTreeSet<usize> {
        let candidates: Vec<usize> = self
            .callables
            .get(name)
            .map(|cs| cs.iter().map(|(f, _)| *f).collect())
            .unwrap_or_default();
        let imported = self
            .graph
            .lookup(&self.files[file].file_path, name)
            .and_then(|r| self.by_path.get(r.source_file.as_str()))
            .filter(|f| candidates.contains(f));
        if let Some(f) = imported {
            return BTreeSet::from([*f]);
        }
        if candidates.contains(&file) {
            return BTreeSet::from([file]);
        }
        let shared = |f: &usize| {
            let a = self.files[file].file_path.split('/');
            a.zip(self.files[*f].file_path.split('/'))
                .take_while(|(x, y)| x == y)
                .count()
        };
        let best = candidates.iter().map(shared).max().unwrap_or_default();
        candidates
            .into_iter()
            .filter(|f| shared(f) == best)
            .collect()
    }

    /// All prefixes under which router `var` in `scope` of `file` is served (D4).
    fn prefixes(&self, file: usize, scope: &str, var: &str, path: &mut Vec<VarKey>) -> Prefixes {
        let key = (file, scope.to_string(), var.to_string());
        if path.contains(&key) || self.steps.get() >= MAX_STEPS {
            return Prefixes::new();
        }
        self.steps.set(self.steps.get() + 1);
        if path.len() >= MAX_DEPTH {
            warn!(
                "route prefixes of {var} in {} dropped: nested past {MAX_DEPTH} levels",
                self.files[file].file_path
            );
            return Prefixes::new();
        }
        path.push(key);
        let out = self
            .param_prefixes(file, scope, var, path)
            .unwrap_or_else(|| {
                // A prefix evaluates in the file that wrote it.
                let expr = |file: usize, prefix: &str| PrefixExpr {
                    file_path: self.files[file].file_path.clone(),
                    expr: prefix.to_string(),
                };
                let mut outer = Prefixes::new();
                let attach = Self::scoped(&self.attach, file, scope, var);
                for (parent_file, parent_scope, parent, prefix) in attach {
                    let chains = self.prefixes(*parent_file, parent_scope, parent, path);
                    merge(
                        &mut outer,
                        chains.into_iter().map(|mut chain| {
                            chain.push(expr(*parent_file, prefix));
                            chain
                        }),
                    );
                }
                if attach.is_empty() {
                    outer.insert(vec![]);
                }
                let own = Self::scoped(&self.own, file, scope, var);
                if own.is_empty() {
                    return outer;
                }
                let mut out = Prefixes::new();
                for prefix in own {
                    merge(
                        &mut out,
                        outer.iter().map(|chain| {
                            let mut chain = chain.clone();
                            chain.push(expr(file, prefix));
                            chain
                        }),
                    );
                }
                out
            });
        path.pop();
        out
    }

    /// `var` as parameter of callable `scope`: union over its callers' arguments.
    /// `None` when `var` is not a parameter.
    fn param_prefixes(
        &self,
        file: usize,
        scope: &str,
        var: &str,
        path: &mut Vec<VarKey>,
    ) -> Option<Prefixes> {
        let index = self
            .callables
            .get(scope)?
            .iter()
            .filter(|(f, _)| *f == file)
            .find_map(|(_, params)| params.iter().position(|p| p.name == var))?;
        let mut out = Prefixes::new();
        let mut callers = 0;
        for site in self.calls.get(scope).into_iter().flatten() {
            if !self.callee_files(site.file, scope).contains(&file) {
                continue;
            }
            callers += 1;
            let args = site.args.iter().enumerate();
            let keyword = args
                .clone()
                .find(|(_, a)| a.assigned_variable.trim() == var);
            let positional = args
                .filter(|(_, a)| a.assigned_variable.trim().is_empty())
                .nth(index);
            if let Some((i, arg)) = keyword.or(positional) {
                // Raw text: Go evaluates `arg.value` in scope, which loses the variable name.
                let value = site.raw.get(i).unwrap_or(&arg.value);
                merge(
                    &mut out,
                    self.prefixes(site.file, &site.scope, value.trim(), path),
                );
            }
        }
        if callers == 0 {
            out.insert(vec![]);
        }
        Some(out)
    }
}

/// Resolver over adapter-produced facts; `facts` holds `(file index, facts)`.
fn resolve_with_facts(
    files: &mut [TypedFileRecord],
    facts: &[(usize, Vec<RouteFact>)],
    graph: &ImportGraph,
    services: &[ServiceDescription],
) {
    if facts.is_empty() {
        return;
    }
    let chains: Vec<Vec<Vec<Vec<PrefixExpr>>>> = {
        let r = Resolver::new(files, facts, graph, services);
        files
            .iter()
            .enumerate()
            .map(|(i, file)| {
                file.endpoints
                    .iter()
                    .map(|e| {
                        // An annotated handler is routed by its declaring type.
                        // Neither: keep extractor-provided chains.
                        let router = e.router_variable.as_ref().or(e.declaring_type.as_ref());
                        let Some(router) = router else {
                            return e.route_prefixes.clone();
                        };
                        let scope = e
                            .enclosing_function
                            .as_deref()
                            .map(bare)
                            .unwrap_or_default();
                        r.steps.set(0);
                        let chains = r.prefixes(i, scope, router, &mut vec![]);
                        if r.steps.get() >= MAX_STEPS {
                            warn!(
                                "route prefixes of {} in {} cut at {MAX_STEPS} steps",
                                e.uri, file.file_path
                            );
                        }
                        if chains.len() >= MAX_CHAINS {
                            warn!(
                                "route prefixes of {} in {} may be truncated at {MAX_CHAINS} chains",
                                e.uri, file.file_path
                            );
                        }
                        chains.into_iter().collect()
                    })
                    .collect()
            })
            .collect()
    };
    for (file, file_chains) in files.iter_mut().zip(chains) {
        for (endpoint, endpoint_chains) in file.endpoints.iter_mut().zip(file_chains) {
            endpoint.route_prefixes = endpoint_chains;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use models::{
        Argument, CallStatement, Callable, Endpoint, Namespace, Parameter, ParsedCallStatement,
        ParsedCallable, RouteFact, Scope,
        ir::{
            ast::CallableAst,
            language::Language,
            project::{ImportGraph, ImportKind, ResolvedImport, TypedFileRecord},
        },
        source_code::SourceSpan,
    };

    use super::{MAX_CHAINS, MAX_STEPS, Resolver, bare, resolve_with_facts};

    fn rec(path: &str) -> TypedFileRecord {
        TypedFileRecord {
            file_path: path.to_string(),
            language: Language::Python,
            imports: vec![],
            entities: vec![],
            endpoints: vec![],
            callables: vec![],
            call_statements: vec![],
            assignments: HashMap::new(),
            enums: vec![],
            raw_restcalls: vec![],
            raw_message_edges: vec![],
            route_facts: vec![],
            declared_types: Default::default(),
        }
    }

    fn ep(uri: &str, router: Option<&str>, enclosing: Option<&str>) -> Endpoint {
        Endpoint {
            uri: uri.to_string(),
            router_variable: router.map(str::to_string),
            enclosing_function: enclosing.map(str::to_string),
            ..Default::default()
        }
    }

    /// Callable named like the Python extractor does: `name(params)`.
    fn callable(name: &str, params: &[&str]) -> ParsedCallable {
        ParsedCallable {
            metadata: Callable {
                name: format!("{name}({})", params.join(", ")),
                signature: String::new(),
                namespace: Namespace::default(),
                parameters: params
                    .iter()
                    .map(|p| Parameter::new(p.to_string(), None, None))
                    .collect(),
                return_type: None,
                is_async: false,
                is_constructor: false,
                hash: String::new(),
                file_path: String::new(),
            },
            ast: CallableAst {
                statements: vec![],
                nested: vec![],
                start: 0,
            },
        }
    }

    /// `args`: `(keyword or "", value)`; `enclosing`: full signature text.
    fn call(callee: &str, args: &[(&str, &str)], enclosing: Option<&str>) -> ParsedCallStatement {
        ParsedCallStatement {
            metadata: CallStatement {
                function_name: callee.to_string(),
                arguments: args
                    .iter()
                    .map(|(k, v)| Argument {
                        assigned_variable: k.to_string(),
                        value: v.to_string(),
                        datatype: None,
                    })
                    .collect(),
                enclosing_function_name: enclosing.map(str::to_string),
                enclosing_class_name: None,
                enclosing_function_hash: None,
                is_self_invoke: false,
                is_super_invoke: false,
                invoked_on: None,
                source_span: SourceSpan::default(),
                is_decorator: false,
            },
            call_span: SourceSpan::default(),
            function_span: None,
            raw_arguments: vec![],
            literal_arguments: vec![],
        }
    }

    fn attach(parent: &str, child: &str, prefix: &str) -> RouteFact {
        RouteFact::Attach {
            scope: Scope::Global,
            parent: parent.to_string(),
            child: child.to_string(),
            prefix: prefix.to_string(),
        }
    }

    fn own(scope: Scope, router: &str, prefix: &str) -> RouteFact {
        RouteFact::Own {
            scope,
            router: router.to_string(),
            prefix: prefix.to_string(),
        }
    }

    fn graph(entries: &[(&str, &str, &str)]) -> ImportGraph {
        ImportGraph {
            resolved_imports: entries
                .iter()
                .map(|(importer, word, source)| {
                    (
                        (importer.to_string(), word.to_string()),
                        ResolvedImport {
                            source_file: source.to_string(),
                            fully_qualified_name: String::new(),
                            kind: ImportKind::Callable,
                        },
                    )
                })
                .collect(),
        }
    }

    /// `(endpoint file, uri, chains)`, chain parts rendered as `file: expr`.
    type Chains = Vec<(String, String, Vec<Vec<String>>)>;

    fn run(
        mut files: Vec<TypedFileRecord>,
        facts: Vec<(usize, Vec<RouteFact>)>,
        g: &ImportGraph,
    ) -> Chains {
        resolve_with_facts(&mut files, &facts, g, &[]);
        let mut out: Chains = files
            .iter()
            .flat_map(|f| {
                f.endpoints.iter().map(|e| {
                    let chains = e
                        .route_prefixes
                        .iter()
                        .map(|chain| {
                            chain
                                .iter()
                                .map(|p| format!("{}: {}", p.file_path, p.expr))
                                .collect()
                        })
                        .collect();
                    (f.file_path.clone(), e.uri.clone(), chains)
                })
            })
            .collect();
        out.sort();
        out
    }

    fn expected(items: &[(&str, &str, &[&[&str]])]) -> Chains {
        items
            .iter()
            .map(|(file, uri, chains)| {
                let chains = chains
                    .iter()
                    .map(|c| c.iter().map(|p| p.to_string()).collect())
                    .collect();
                (file.to_string(), uri.to_string(), chains)
            })
            .collect()
    }

    /// `app.py` mounts `app_v1` at `/v1` and passes it to `helper(app)` in `routes.py`.
    fn mounted_helper(
        dir: &str,
        prefix: &str,
    ) -> (Vec<TypedFileRecord>, Vec<(usize, Vec<RouteFact>)>) {
        let mut app = rec(&format!("{dir}/app.py"));
        app.call_statements
            .push(call("add_routes_v1", &[("", "app_v1")], None));
        let mut routes = rec(&format!("{dir}/api/routes.py"));
        routes.callables.push(callable("add_routes_v1", &["app"]));
        routes
            .endpoints
            .push(ep("/x", Some("app"), Some("add_routes_v1")));
        (
            vec![app, routes],
            vec![(0, vec![attach("app", "app_v1", &format!("\"{prefix}\""))])],
        )
    }

    #[test]
    fn bare_go_signatures() {
        assert_eq!(
            bare("func (s *Server) routes(r chi.Router) http.Handler"),
            "routes"
        );
        assert_eq!(bare("func main()"), "main");
        assert_eq!(bare("func Map[T any](x T)"), "Map");
        assert_eq!(bare("create_router() -> Any"), "create_router");
    }

    #[test]
    fn go_group_param_across_files() {
        let mut main = rec("svc/main.go");
        main.call_statements
            .push(call("registerRoutes", &[("", "api")], Some("func main()")));
        let mut routes = rec("svc/routes.go");
        routes.callables.push(callable("registerRoutes", &["g"]));
        routes
            .endpoints
            .push(ep("/health", Some("g"), Some("registerRoutes")));
        let fact = RouteFact::Attach {
            scope: Scope::Function("func main()".to_string()),
            parent: "r".to_string(),
            child: "api".to_string(),
            prefix: "\"/api\"".to_string(),
        };
        let out = run(vec![main, routes], vec![(0, vec![fact])], &graph(&[]));
        assert_eq!(
            out,
            expected(&[("svc/routes.go", "/health", &[&["svc/main.go: \"/api\""]])])
        );
    }

    #[test]
    fn attach_prefix() {
        let mut f = rec("svc/app.py");
        f.endpoints.push(ep("/x", Some("sub"), None));
        let out = run(
            vec![f],
            vec![(0, vec![attach("app", "sub", "\"/v3\"")])],
            &graph(&[]),
        );
        assert_eq!(
            out,
            expected(&[("svc/app.py", "/x", &[&["svc/app.py: \"/v3\""]])])
        );
    }

    #[test]
    fn own_then_outer_prefix() {
        let mut f = rec("svc/app.py");
        f.endpoints.push(ep("/{id}", Some("r"), None));
        let facts = vec![(
            0,
            vec![
                own(Scope::Global, "r", "\"/items\""),
                attach("app", "r", "\"/api\""),
            ],
        )];
        let out = run(vec![f], facts, &graph(&[]));
        assert_eq!(
            out,
            expected(&[(
                "svc/app.py",
                "/{id}",
                &[&["svc/app.py: \"/api\"", "svc/app.py: \"/items\""]]
            )])
        );
    }

    #[test]
    fn expression_kept_as_written() {
        let mut f = rec("svc/routes.py");
        f.endpoints
            .push(ep("/consigns", Some("router"), Some("create_router")));
        let scope = Scope::Function("create_router() -> Any".to_string());
        let facts = vec![(0, vec![own(scope, "router", "BASE_PATH")])];
        let out = run(vec![f], facts, &graph(&[]));
        assert_eq!(
            out,
            expected(&[(
                "svc/routes.py",
                "/consigns",
                &[&["svc/routes.py: BASE_PATH"]]
            )])
        );
    }

    #[test]
    fn param_followed_across_two_calls() {
        let mut app = rec("svc/app.py");
        app.call_statements
            .push(call("add_routes_v1", &[("", "app_v1")], None));
        let mut init = rec("svc/api/v1/__init__.py");
        init.callables.push(callable("add_routes_v1", &["app"]));
        init.call_statements.push(call(
            "add_routes_clinical",
            &[("", "app")],
            Some("add_routes_v1(app) -> Any"),
        ));
        let mut clinical = rec("svc/api/v1/clinical.py");
        clinical
            .callables
            .push(callable("add_routes_clinical", &["app"]));
        clinical.endpoints.push(ep(
            "/cases/{case_id}",
            Some("app"),
            Some("add_routes_clinical"),
        ));
        let facts = vec![(0, vec![attach("app", "app_v1", "\"/v1\"")])];
        let out = run(vec![app, init, clinical], facts, &graph(&[]));
        assert_eq!(
            out,
            expected(&[(
                "svc/api/v1/clinical.py",
                "/cases/{case_id}",
                &[&["svc/app.py: \"/v1\""]]
            )])
        );
    }

    #[test]
    fn callee_via_import_graph_beats_name_match() {
        let mut app = rec("svc/app.py");
        app.call_statements
            .push(call("add_routes_v1", &[("", "app_v1")], None));
        let mut one = rec("svc/one.py");
        one.callables.push(callable("add_routes_v1", &["app"]));
        one.endpoints
            .push(ep("/x", Some("app"), Some("add_routes_v1")));
        let mut two = rec("svc/two.py");
        two.callables.push(callable("add_routes_v1", &["app"]));
        two.endpoints
            .push(ep("/x", Some("app"), Some("add_routes_v1")));
        let facts = vec![(0, vec![attach("app", "app_v1", "\"/v1\"")])];
        let g = graph(&[("svc/app.py", "add_routes_v1", "svc/one.py")]);
        let out = run(vec![app, one, two], facts, &g);
        assert_eq!(
            out,
            expected(&[
                ("svc/one.py", "/x", &[&["svc/app.py: \"/v1\""]]),
                ("svc/two.py", "/x", &[&[]]),
            ])
        );
    }

    #[test]
    fn same_helper_name_other_service_not_mixed() {
        let (mut files, mut facts) = mounted_helper("a", "/v1");
        let (b_files, b_facts) = mounted_helper("b", "/v9");
        facts.extend(b_facts.into_iter().map(|(i, f)| (i + files.len(), f)));
        files.extend(b_files);
        let out = run(files, facts, &graph(&[]));
        assert_eq!(
            out,
            expected(&[
                ("a/api/routes.py", "/x", &[&["a/app.py: \"/v1\""]]),
                ("b/api/routes.py", "/x", &[&["b/app.py: \"/v9\""]]),
            ])
        );
    }

    fn reused_helper() -> (Vec<TypedFileRecord>, Vec<(usize, Vec<RouteFact>)>) {
        let mut app = rec("svc/app.py");
        app.call_statements
            .push(call("routes.add_routes", &[("", "app_v1")], None));
        app.call_statements
            .push(call("add_routes", &[("app", "app_v3")], None));
        let mut routes = rec("svc/routes.py");
        routes.callables.push(callable("add_routes", &["app"]));
        routes
            .endpoints
            .push(ep("/alive", Some("app"), Some("add_routes")));
        let facts = vec![(
            0,
            vec![
                attach("app", "app_v1", "\"/v1\""),
                attach("app", "app_v3", "\"/v3\""),
            ],
        )];
        (vec![app, routes], facts)
    }

    /// One endpoint, unchanged URI, two chains: pass 3 does the cloning.
    #[test]
    fn helper_reused_by_two_mounts_records_two_chains() {
        let (files, facts) = reused_helper();
        let out = run(files, facts, &graph(&[]));
        assert_eq!(
            out,
            expected(&[(
                "svc/routes.py",
                "/alive",
                &[&["svc/app.py: \"/v1\""], &["svc/app.py: \"/v3\""]]
            )])
        );
    }

    #[test]
    fn unknown_expression_recorded_verbatim() {
        let mut f = rec("svc/app.py");
        f.endpoints.push(ep("/x", Some("r"), None));
        let facts = vec![(
            0,
            vec![
                own(Scope::Global, "r", "settings.base"),
                attach("app", "r", "\"/api\""),
            ],
        )];
        let out = run(vec![f], facts, &graph(&[]));
        assert_eq!(
            out,
            expected(&[(
                "svc/app.py",
                "/x",
                &[&["svc/app.py: \"/api\"", "svc/app.py: settings.base"]]
            )])
        );
    }

    #[test]
    fn recursive_helper_terminates() {
        let mut app = rec("svc/app.py");
        app.call_statements.push(call("h", &[("", "app_v1")], None));
        let mut h = rec("svc/h.py");
        h.callables.push(callable("h", &["app"]));
        h.call_statements
            .push(call("h", &[("", "app")], Some("h(app) -> Any")));
        h.endpoints.push(ep("/x", Some("app"), Some("h")));
        let facts = vec![(0, vec![attach("app", "app_v1", "\"/v1\"")])];
        let out = run(vec![app, h], facts, &graph(&[]));
        assert_eq!(
            out,
            expected(&[("svc/h.py", "/x", &[&["svc/app.py: \"/v1\""]])])
        );
    }

    #[test]
    fn no_facts_no_change() {
        let mut f = rec("svc/App.java");
        f.endpoints.push(ep("/x", None, None));
        let out = run(
            vec![f],
            vec![(0, vec![attach("app", "sub", "\"/v3\"")])],
            &graph(&[]),
        );
        assert_eq!(out, expected(&[("svc/App.java", "/x", &[])]));
    }

    #[test]
    fn routerless_endpoint_keeps_preset_chain() {
        let (mut files, facts) = mounted_helper("svc", "/v1");
        let mut java = rec("svc/A.java");
        let mut e = ep("/x", None, None);
        e.route_prefixes = vec![vec![models::endpoints::PrefixExpr {
            file_path: "svc/A.java".to_string(),
            expr: "\"/api\"".to_string(),
        }]];
        java.endpoints.push(e);
        files.push(java);
        let out = run(files, facts, &graph(&[]));
        assert!(out.contains(&(
            "svc/A.java".to_string(),
            "/x".to_string(),
            vec![vec!["svc/A.java: \"/api\"".to_string()]]
        )));
    }

    #[test]
    fn output_independent_of_file_order() {
        let case = || {
            let (mut files, mut facts) = reused_helper();
            let (more, more_facts) = mounted_helper("b", "/v9");
            facts.extend(more_facts.into_iter().map(|(i, f)| (i + files.len(), f)));
            files.extend(more);
            (files, facts)
        };
        let (files, facts) = case();
        let forward = run(files, facts, &graph(&[]));

        let (mut files, facts) = case();
        let last = files.len() - 1;
        files.reverse();
        let facts = facts.into_iter().map(|(i, f)| (last - i, f)).collect();
        let backward = run(files, facts, &graph(&[]));
        assert_eq!(forward, backward);
        // Chains only: pass 2 never clones.
        assert_eq!(forward.len(), 2);
    }

    /// 7 attach levels, 4 non-literal mounts each: 4^7 chains uncapped.
    #[test]
    fn chains_capped_deterministically() {
        let facts: Vec<RouteFact> = (1..=7)
            .flat_map(|level| {
                (0..4).map(move |width| {
                    attach(
                        &format!("r{}", level + 1),
                        &format!("r{level}"),
                        &format!("settings.a{level}_{width}"),
                    )
                })
            })
            .collect();
        let case = |facts: Vec<RouteFact>| {
            let mut f = rec("svc/app.py");
            f.endpoints.push(ep("/x", Some("r1"), None));
            run(vec![f], vec![(0, facts)], &graph(&[]))
        };
        let forward = case(facts.clone());
        assert_eq!(forward[0].2.len(), MAX_CHAINS);
        assert_eq!(forward, case(facts.into_iter().rev().collect()));
    }
    /// Module attachment of `app/urls.py` etc., under `root`, prefix `"api/"`.
    fn attach_module(paths: &[&str], child: &str) -> RouteFact {
        RouteFact::AttachModule {
            scope: Scope::Global,
            parent: "root".to_string(),
            paths: paths.iter().map(|p| p.to_string()).collect(),
            child: child.to_string(),
            prefix: "\"api/\"".to_string(),
        }
    }

    /// Endpoint `items/` on router `routes` in `path`.
    fn routes_file(path: &str) -> TypedFileRecord {
        let mut f = rec(path);
        f.endpoints.push(ep("items/", Some("routes"), None));
        f
    }

    #[test]
    fn module_attachment_crosses_files() {
        let out = run(
            vec![rec("svc/proj/urls.py"), routes_file("svc/app/urls.py")],
            vec![(0, vec![attach_module(&["app/urls.py"], "routes")])],
            &graph(&[]),
        );
        assert_eq!(
            out,
            expected(&[(
                "svc/app/urls.py",
                "items/",
                &[&["svc/proj/urls.py: \"api/\""]]
            )])
        );
    }

    #[test]
    fn module_attachment_nearest_wins() {
        let out = run(
            vec![
                rec("svc/proj/urls.py"),
                routes_file("svc/app/urls.py"),
                routes_file("app/urls.py"),
            ],
            vec![(0, vec![attach_module(&["app/urls.py"], "routes")])],
            &graph(&[]),
        );
        assert_eq!(
            out,
            expected(&[
                ("app/urls.py", "items/", &[&[]]),
                (
                    "svc/app/urls.py",
                    "items/",
                    &[&["svc/proj/urls.py: \"api/\""]]
                ),
            ])
        );
    }

    #[test]
    fn module_attachment_ignores_other_service() {
        let out = run(
            vec![
                rec("svc_a/proj/urls.py"),
                routes_file("svc_b/accounts/urls.py"),
            ],
            vec![(0, vec![attach_module(&["accounts/urls.py"], "routes")])],
            &graph(&[]),
        );
        assert_eq!(
            out,
            expected(&[("svc_b/accounts/urls.py", "items/", &[&[]])])
        );
    }

    #[test]
    fn module_attachment_from_root_file_uses_bare_path() {
        let out = run(
            vec![rec("urls.py"), routes_file("app/urls.py")],
            vec![(0, vec![attach_module(&["app/urls.py"], "routes")])],
            &graph(&[]),
        );
        assert_eq!(
            out,
            expected(&[("app/urls.py", "items/", &[&["urls.py: \"api/\""]])])
        );
    }

    #[test]
    fn module_attachment_first_path_preferred_within_level() {
        let out = run(
            vec![
                rec("svc/urls.py"),
                routes_file("svc/app.py"),
                routes_file("svc/app/__init__.py"),
            ],
            vec![(
                0,
                vec![attach_module(&["app.py", "app/__init__.py"], "routes")],
            )],
            &graph(&[]),
        );
        assert_eq!(
            out,
            expected(&[
                ("svc/app.py", "items/", &[&["svc/urls.py: \"api/\""]]),
                ("svc/app/__init__.py", "items/", &[&[]]),
            ])
        );
    }

    #[test]
    fn module_attachment_skips_including_file() {
        let mut proj = routes_file("proj/api/urls.py");
        proj.endpoints.clear();
        let out = run(
            vec![proj, routes_file("api/urls.py")],
            vec![(0, vec![attach_module(&["api/urls.py"], "routes")])],
            &graph(&[]),
        );
        assert_eq!(
            out,
            expected(&[("api/urls.py", "items/", &[&["proj/api/urls.py: \"api/\""]])])
        );
    }

    /// 6 layers across files, fan-in 10: 10^0 + ... + 10^6 = 1_111_111 calls uncapped.
    // ponytail: guards the walk budget only, no timing; memoize per router if the cap bites real projects.
    #[test]
    fn wide_layers_stop_at_step_budget() {
        let files: Vec<TypedFileRecord> = (0..=6).map(|k| rec(&format!("svc/l{k}.py"))).collect();
        let facts: Vec<(usize, Vec<RouteFact>)> = (1..=6)
            .map(|k| {
                let layer = (0..10)
                    .flat_map(|i| {
                        (0..10).map(move |j| RouteFact::AttachModule {
                            scope: Scope::Global,
                            parent: format!("r{i}"),
                            paths: vec![format!("l{}.py", k - 1)],
                            child: format!("r{j}"),
                            prefix: format!("settings.a{k}_{i}"),
                        })
                    })
                    .collect();
                (k, layer)
            })
            .collect();
        let g = graph(&[]);
        let walk = || {
            let r = Resolver::new(&files, &facts, &g, &[]);
            let chains = r.prefixes(0, "", "r0", &mut vec![]);
            (r.steps.get(), chains)
        };
        let (steps, chains) = walk();
        assert_eq!(steps, MAX_STEPS);
        assert!(!chains.is_empty());
        assert_eq!((steps, chains), walk());
    }
}
