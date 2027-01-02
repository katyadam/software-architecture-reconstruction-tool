# Design

## Placement

- `go-extractor/src/extraction/open_texts.rs`: texts with open parts. In a scope with the name `{?}`, a sum or `fmt.Sprintf` is a text, with marks around the source of each part without a value.
- `go-extractor/src/extraction/message_edge_project/open_keys.rs`: the keys of messages, and what callers pass for the parameters in them.

## Decisions

- The arguments of calls stay as they are, since urls and other brokers use them. Only if a message needs it, a file is read a second time with open parts. Without the marks, the texts of the second run are those of the first, which tells which ones belong together.
- The mark is the one that requests already use for parameters (`MARK` in `call_statements`). A part that is no parameter has another character behind the first mark, so it never takes a value from a caller.
- The field keeps its source text, as in Java and Python.
- If a variable changes in a way that is not an append, nothing is known of it.
