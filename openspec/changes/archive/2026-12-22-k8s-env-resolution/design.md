# Design

## Context

`ScopedEnv` (#101) knows which directory or compose service owns a value. Kubernetes manifests lie outside the service directories, so the directory cannot tell the owner. Python env lookups stay plain text through all passes.

## Goals / Non-Goals

**Goals:**
- A lookup reads the value of the service that runs the code, or no value.
- A value never reaches another service.

**Non-Goals:**
- Running kustomize or helm.
- Dropping links on unresolved text (#173).

## Decisions

- **Owner by exact name.** Keys of a container: container name, image name without registry and tag, and the workload name if it is the only container. Keys of a service: configured name, directory name, first host label of its URLs. Compared in lower case with `_` as `-`. All matches must name one service. Suffix matches are not used: `federated-shop-backend` ends in `backend` too.
- **Base first, then agreeing overlays.** For a ConfigMap key the definitions nearest to the workload file count. Only if they lack the key do generator literals of kustomizations that include the workload count, and Deployment patches only for names the base does not set. Several values on the deciding level mean the name is set but unknown.
- **Set but unknown is not unset.** Such a name blocks the dotenv files and the default in the code. A secret also blocks the default in the code, but a dotenv value of the service is accepted, because a secret has no other visible value. `kind: Secret` documents are never read.
- **The reader decides.** A lookup is resolved where it is read, not where it is declared. A shared settings module gives each service its own value, and a constant of one service never brings its value into another.
- **Neutral form.** The Python AST gives a lookup as a call of `$env` with the name and the literal default, and the per-file attributes hold `$env.NAME`. Pass 3 needs no language branch. In Go the extractor already reduces `os.Getenv("X")` to the bare name `X`, which is looked up by exact name.
- **No value through imports.** Module constants are evaluated twice, with and without the deployment. A file that runs in another environment sees the second result and resolves the lookup text itself.
- **Django class views.** The loggers of the issue POST to `as_view()` routes, which were all GET. The class gives the methods. Without it no resolved host can become a link.
- **Launched containers.** A manifest written in code is a deployment fact as well. The service that launches it evaluates the value. The reader must have no manifest of its own, read at least half of the listed names, and all matching lists must agree.
- **Default input of `cli` stays.** `agentic` reads the deployment always, because the matches depend on it. `cli` is the baseline and does it with `--scrape` only.

## Placement

- Manifests, ConfigMaps, kustomizations, owners: `env-scraper/src/kubernetes/`.
- Lookup order: `env-scraper/src/scoped.rs`.
- Python lookup syntax: `statix/src/python/env_lookup.rs`, used by the AST parser there.
- Python container lists in code: `python-extractor/src/extraction/container_env.rs`.
- Methods of class-based views: `python-extractor/src/extraction/endpoints/class_views.rs`.
- urllib rule: `python-extractor/src/extraction/restcalls/identification/urllib.rs`.
- Binding per file: `extractor-runtime/src/pipeline/pass3/env_lookups.rs`. Language-neutral.

## Risks / Trade-offs

- [One side of a link resolves and the other does not] -> The link is lost. The value of the other side is unknown, and taking it from the first service would be a leak.
- [A parameter with the name of a constant, such as `control_topic`, is still resolved by name] -> As before.
