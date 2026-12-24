# Design

## What the benchmark says

HTTP edges in the saved results of `branch-and-return-values` (75 corpora, `cli` and `agentic`) that a call with a literal host outside the configuration supports. Self edges from `localhost` are left out.

| Corpus | Host in the call | Edges | Only support | Oracle |
| --- | --- | --- | --- | --- |
| empaia | `aaa` | workbench -> auth | yes | tp |
| empaia | `mps` (and `mds`, `cli` only) | workbench -> marketplace, medical-data | no | tp |
| xb-go-microservices | `logger-service`, `authentication-service`, `mail-service` | 5 | yes | tp |
| xb-go-microservices-ecommerce | `catalog-service` | order -> catalog | yes | tp |
| xb-kafka-ml (`agentic` only) | `federated-backend`, `backend` | 3 | yes | tp |
| xb-sample-microservices | `c.CartService`, `c.ProductCatalogService` (Go fields without a value) | 2 | yes | tp |
| msd-apssouza22, `comp` | `todo` | api_gateway -> reminder | yes | fp |

- A single-label unknown name is mostly a real service: an alias, or the name of a service that the configuration lists without a url. It keeps the fallback.
- A name with a dot can be a source expression without a value. It keeps the fallback, unless it has a public ending.
- No edge rests on a public host, an IP, a Kubernetes name, or a host that another service has in the configuration. The benchmark cannot judge those rules; they are justified below.

## The rule

`limiting_host` gives the host that limits a call, or none. In this order:

1. The host is configured: that host.
2. `name.ns.svc` with anything after it: `name`, if configured, else none.
3. A public name: the host itself. No service has it, so the call reaches nobody.
4. `name.ns`: `name`, if configured, else none.
5. Otherwise none.

A trailing dot is ignored. A host that is no lower-case DNS name can only match step 1: it has a hole (`{env}.example.com`) or holds an expression as source text (`c.CartService`, `pick(env).example.com`, Python `"env".example.com`). Names are compared as a whole, never by prefix.

Public means: ends in `com`, `org`, `net`, `edu`, `gov` or `mil`, or has at least three labels and a two-letter ending (country code). `billing.qa` and `billing.dev` can be a service in a namespace, so they are not public. The price: `example.io` and `api.example.dev` still fall back. The full list of endings would need a dependency and would claim names like `billing.dev`.

An IP address keeps the fallback: it can be the machine that a service of the project runs on.

`localhost` was never a model for this: `is_reflexive` runs first and sends it to the caller's own endpoints.

Python wrote the bare name too, if the last part of a `+` chain is a name: `"http://" + env + ".example.com" + PATH`. It now writes `http://{env}.example.com/...`, in hosts with a dot only. There it is the last evaluation step, so it is known which names have no value.

## Weak edges

HTTP links have no class for weak evidence; `guess` and `unresolved` exist for message fields only. `http_one` in `agentic/matcher/src/plan.rs` could treat a match without a limiting host as not strong, so that `--jev` checks it. Not done here: it changes paid Jev input.

## Placement

| Piece | Where |
| --- | --- |
| `limiting_host` | `models/src/interaction_kind/call_host.rs` |
| Callers: `scope` | `synthesizer/src/sdg/matching.rs`, `agentic/matcher/src/http/mod.rs` (a copy of the former) |
| `Language::marks_unknown_names` | `models/src/ir/language.rs` |
| `mark_names_in_host` | `python-extractor/src/extraction/restcalls/evaluation/uri_generator.rs` |
| Urls of all configuration entries with the same name | `agentic/matcher/src/services.rs` |
| The same for `cli` | `synthesizer/src/sdg/builder.rs` |

The last two are needed because a host counts as configured if any entry has it, while an endpoint only had the urls of one entry.

## Known limits

- A configured gateway without endpoints now keeps its calls: the service behind it is no longer linked by the path. That is what issue #204 asks for, and what already happened if the gateway had one endpoint with that method. Following the gateway's routes would be a new feature.
- A caller that uses its own Kubernetes name, or its own host with another port, is linked to nobody. Before, it was linked to other services.
- Go calls to a public host still fall back to the path, see below.

## Go

Go evaluation leaves a name without a value as bare text. `fmt.Sprintf("http://%s.example.com", env)`, `"http://" + env + ".example.com"` and `"http://" + node.net` read as `env.example.com` and `node.net`, just like literal hosts. So steps 3 and 4 do not apply to Go: only an equal host or a `.svc` name limits the call. The language is known from the caller's file, as for test code.

Marking such names as holes in `go-extractor` was tried and dropped:
- All Sprintf arguments: later passes replace names inside the text, so `{c.CartService}` became `{cart:8080}`; 7 tests failed.
- Only names in hosts that read as public: most evaluation scopes hold literals without quotes, so the known constant `shop.example.com` became a hole too, and a call to that configured host was linked to other services. It also changed path holes and topics that end in `.org`.

It needs values that carry whether they are known through the whole Go evaluation.
