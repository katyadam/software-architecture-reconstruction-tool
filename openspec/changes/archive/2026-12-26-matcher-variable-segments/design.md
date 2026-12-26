# Design

## Decisions

- **Only within a service.** With an unknown host the candidates come from several services. A variable of one service says nothing about the others, so a gateway and its target, or two versions of a service, each keep their own best endpoint. No service edge can disappear.
- **Whole unknown segments only.** `order-{id}`, `v{n}` and `{a}.json` hold known text. In such a segment both endpoints must be the same, else both stay.
- **Same elsewhere.** The other segments must have the same text or both a variable. An endpoint that is better in one segment and different in another removes nothing.
- **Only variables that take one value win**: `{id}`, `{id:[0-9]+}`, `:id`. `**`, `{path:.*}`, `{path:path}` and `{rest...}` take the rest of a path and are often gateway routes or fallbacks. They do not win and do not lose. `{kind:card|cash}` takes only listed values and does not win either.
- **Python converters.** `<path:rest>` of Flask and Django became `{rest}`, which hides that it takes several segments. It is now `{rest:path}`, the form FastAPI has.
- **A constant is no unknown value.** `{Paths.CANCEL}` is one fixed text that the extractor does not know, so fixed texts stay. The same holds for an endpoint segment `{CANCEL_PATH}`. It is recognised by a name in upper case, the convention in Java, Python and Go settings.
- **A leading hole of a target without a scheme is the base url**, as in the other rules, not an unknown value.
- **Partly known values.** A call evaluated to several targets is several calls here, each with its own text, so nothing changes for them.

Alternative: a score per candidate. Rejected: it orders endpoints that differ in unrelated segments.

## Placement

- `models/src/path_variables.rs` (new): when one endpoint path fits better than another. It is used by both matchers and knows no language.
- `synthesizer/src/sdg/matching.rs` and `agentic/matcher/src/http/mod.rs`: `drop_dominated` asks it for endpoints of the same service. The agentic matcher is a copy, so both change.
- IMCG: no change, it takes the requests of the SDG. `jev_match.rs`: no change, it takes them too.
- `python-extractor/src/extraction/endpoints/identification/decorator.rs`: the `path` converter.

## Risks

- `/order/{action}` whose value is always `cancel` loses `/order/cancel` if `/order/{id}` exists. The call text does not tell; the values of a caller are resolved before the matcher.
- With `--jev`, a call with one endpoint left counts as decided and is not sent to Jev. This is wanted: the rule is a static decision like the others.
- An unknown constant that Java code first stores in a variable arrives as `{value}`, so it counts as an unknown value. Its name is lost in `java-extractor`, not here.
- A Go field `{order.ID}` looks like a constant, so the fixed texts stay, as before this change.
- `<any(a, b):kind>` of Flask becomes `{kind}`, which hides the list.
