# Design

## Decisions

- **Only `agentic`.** `limiting_host` in `models` serves both tools and stays as it is. `agentic` calls it a second time with the names as urls, so that cluster forms, case and Go rules are the same for them.
- **Configured urls first.** A name that is the host of a configured url is left out: the url decides, as before.
- **The mapping of compose services is the one of env values and manifests**: the service directory that holds the build context, and `sole_owner` for names. Two different answers are none.
- **A context tells nothing if another service lies in that service**, as with `context: .` and a `dockerfile` elsewhere, or if it is a stand-in below a test folder.
- **A compose service that is not configured claims its names too.** An alias that `beta` shares with a pulled image decides nothing. Another file that runs the same compose service from an image does not count against it.
- **The names are read in `Deployment::read`**, which reads all YAML files already. No other walk over the project.
- **A call by a name of the caller is reflexive**, as with its url.

## Known limits

- Published ports of a compose file (`8082:8080`) are no ports of a service: only the ports of configured urls count.
- All compose files of a project count as one network.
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
