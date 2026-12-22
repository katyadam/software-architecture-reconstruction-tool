# Design

## Source form

`raw_message_edges` hold exchange, routing key, queue and topic in source form: a literal keeps its quotes, any other text is an expression. Pass 3 removes the quotes. No new field on `MessageEdge`, so the output is unchanged.

`resolve_value` in Pass 3 is the one place that sees all three outcomes: literal, resolved, or left as source text. Issue #173 can report that outcome from there.

Alternative: a set of literal fields on `MessageEdge`. Rejected: every value variant in Go project resolution would need its own flag next to the text.

## Go

Go evaluates assignments and arguments during extraction and stores them without quotes. Many readers (REST calls, endpoints, exported call arguments) depend on that, so the text stays and a flag is stored beside it. `source_form.rs` puts the quotes back for message edges.

## Placement

| Piece | Where |
| --- | --- |
| `unquote`, `literal_source` | `statix/src/strings.rs` |
| Go source form | `go-extractor/src/extraction/source_form.rs` |
| Java and Python cleaning | `message_edges/mod.rs` of each extractor |
| Literal check | `extractor-runtime/src/pipeline/pass3/message_edges.rs`, language-neutral |
