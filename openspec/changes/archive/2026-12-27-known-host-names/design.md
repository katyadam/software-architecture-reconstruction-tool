# Design

## Decisions

- **Only `agentic`.** `limiting_host` in `models` serves both tools and stays as it is. `agentic` calls it a second time with the names as urls, so that cluster forms, case and Go rules are the same for them.
- **Configured urls first.** Names count only if the host is in no configured url: with the url `stock.b.svc`, the name `stock` does not take the call, nor one to the short form `stock.b`.
- **The mapping of compose services is the one of env values and manifests**: the service directory that is the build context, and the name of the service. Two different answers are none. The name of a directory is not enough: `beta/server` is not each `server`.
- **A context tells nothing if another service lies in it**, as with `context: .` and a `dockerfile` elsewhere. A folder inside a service tells nothing either: it can hold a helper, `./beta/keycloak`, or a mock.
- **In Go code only names with `-` count.** Go targets hold the bare name of an unknown variable: `http://server/items` can come from `"http://" + server`.
- **A compose service that is not configured claims its names too.** An alias that `beta` shares with a pulled image decides nothing. Its key does not: another file can run the same compose service from an image.
- **The names are read in `Deployment::read`**, which reads all YAML files already. No other walk over the project.
- **A call by a name of the caller is reflexive**, as with its url.

## Known limits

- Published ports of a compose file (`8082:8080`) are no ports of a service: only the ports of configured urls count.
- All compose files of a project count as one network.
- An alias that a second compose file repeats for the same key, but without a `build`, decides nothing.
- Go: names without `-`, and an unknown namespace with a dot (`cfg.Namespace`), decide nothing.
- Names of Kubernetes `Service` objects are not read.
- `beta-service` is not `beta`, and `beta.{x}` without `svc` stays unknown: `{x}` can be a public domain.
- Targets of gateway routes do not use the names of compose files.
- A known service without a fitting endpoint gets no link, also if it only passes requests on. This is the rule for configured urls.

## Placement

| Piece | File |
|---|---|
| Names and their owners | `env-scraper/src/host_names.rs` (new) |
| Reading the files | `env-scraper/src/kubernetes/mod.rs` |
| Hosts, ports, cluster names of a call | `agentic/matcher/src/http/hosts.rs` (new) |
