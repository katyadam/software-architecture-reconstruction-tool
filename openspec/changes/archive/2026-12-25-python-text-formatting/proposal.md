# Proposal

## Why

A Python URL that `format`, `%` or `replace` builds has no known host (#182). The call then links to every service with the path, or gives no edge at all. `os.getenv("X", "http://beta")` in a function loses its default in `cli`, although it counts at module level.

## What Changes

- `format`, `%`, `replace`, `strip` and `"/".join([..])` on a known text are evaluated: in a variable, in the argument of the call, at module level and in topics that a variable holds.
- An unknown value in them is a hole, as in an f-string.
- Where no deployment was read, a lookup in a function has the default in the code.

- A host that the compose files of the project only pull, while they build others, is no service of the project. Better values make such hosts visible, and the path alone linked them to a service.

## Capabilities

### New Capabilities

### Modified Capabilities
- `python-restcall-targets`: texts that methods build.
- `deployment-env-values`: the default of a local lookup.
- `call-hosts`: a pulled service is outside the project.

## Impact

- Code: `statix`, `python-extractor`, one line in `extractor-runtime`. Java and Go have no text methods, so their results stay. The rule for pulled services holds for every language.
- Output: `cli` and `agentic`.
- Not covered: `urljoin`, a topic text directly in the argument, `{user.id}` with a known object, padded values, `"%s" % row` where a variable holds the dictionary, a pulled gateway that passes calls on to a service of the project.

## Placement

| Piece | File |
|---|---|
| What the methods and `%` give | `statix/src/python/text_methods.rs` |
| Evaluation of such a call, neutral | `statix/src/text_calls.rs` |
| `%`, dictionaries and lists as arguments | `statix/src/python/parser/expressions.rs` |
| Text methods in the URL of a call | `python-extractor/src/extraction/restcalls/evaluation/text_calls.rs` |
| Hosts that are only pulled | `env-scraper/src/pulled_services.rs` |
