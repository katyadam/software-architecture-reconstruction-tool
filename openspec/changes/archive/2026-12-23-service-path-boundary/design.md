# Design

## What counts as most specific

The base with the most components. If two bases have as many, the one nearest the start of the path: `billing/src/com/order/X.java` belongs to `billing`, not to a service at `order`. If two services have the same base, the first one configured, as before. The Kubernetes lookup still gives no owner then.

## Fragments

File paths start with the project directory as given on the command line, so a base is often a fragment of the path. It may match anywhere, at its first occurrence. An absolute base names its start and matches there only. So does `./x` if the file path starts with `./` too; otherwise `./order` would claim `./lib/order`, which it did not before. For any other path `./x` is read like `x`, as the Kubernetes lookup already did.

The rule does not know the project directory. If a directory above the project has the name of a service, that service ties with the real owner and wins, because it is nearer the start. Before, the configuration order decided this.

## Placement

| Piece | Where |
| --- | --- |
| `base_match`, `assign_service` | `models/src/configuration.rs` |
| Callers | `extractor-runtime` attribution, `pipeline/facts`, `pass3/llm_enhance`; `env-scraper/src/kubernetes/owner.rs` |

`env-scraper/src/scoped.rs` matches directories of env files and `cli/src/messaging_links.rs` matches Maven modules, both already by component. Neither reads a base directory.
