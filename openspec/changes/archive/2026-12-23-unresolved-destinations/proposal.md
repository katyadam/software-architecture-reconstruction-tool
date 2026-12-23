# Proposal

## Why

Two services that read the same environment variable or field name were linked, because an unresolved destination keeps its source text and equal text counted as an equal destination (issue #173). Each service may get another value, so equal text proves nothing.

## What Changes

- A message edge lists the destination fields whose value is not known, in the new field `unresolved`. Old files without it still load.
- An unresolved field names the project declaration it reads, if there is one. Two services that read the same declaration are still linked.
- A value taken from a constant with only a similar name is marked as a guess; it still links.
- `agentic`, and `cli --scrape`: no link on unresolved text alone.
- `cli` without `--scrape`: the link stays, and its message has `unresolved: true`.
- More destinations get a value, so that correct links do not rest on text: Java constants by their own class, Go constants of project packages.
- `.env_example` and `.env-example` count as example files.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: unresolved marks, definitions, when two destinations agree.
- `agentic-static-matcher`: address of an unresolved destination.
- `deployment-env-values`: more names of example files.

## Impact

- Code: `models`, Pass 3 of `extractor-runtime`, `go-extractor`, `java-extractor`, `synthesizer`, `agentic/matcher`, `cli`, `env-scraper`.
- Output: additive fields only. `agentic` and `cli --scrape` lose links that rested on text.
- Not covered: RabbitMQ bindings in `agentic`, which never became points.
