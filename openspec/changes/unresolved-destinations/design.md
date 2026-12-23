# Design

## Mark and definition

`MessageEdge.unresolved` lists `{field, definition}`. Pass 3 sets it, because only Pass 3 sees whether a text is a literal, a value or left as source. A later step that gives a field a value clears its mark: Spring placeholders and the user's constants.

`definition` is `<file or package dir>#<path>` of the declaration the text reads. Two fields agree when both values are known and equal, or both are unresolved with the same definition.

Alternative: replace an unresolved text by the definition. Rejected: the text is in the output and `cli` must keep its links.

## Known or not

The environments of Pass 3 hold values and source expressions as the same plain text. A text counts as source if some declaration in the project has it as a non-literal value. A constant found only by a name suffix is a guess and stays unresolved.

## Two policies

`cli` without `--scrape` reads no deployment, so nearly every variable would be unknown; dropping would lose correct links. It keeps and marks them. `agentic` and `cli --scrape` read the deployment, and drop.

A queue that one service both binds and consumes needs no proof: the service is the target in both cases.

## Placement

| Piece | Where |
| --- | --- |
| Mark, agreement | `models/src/communication.rs` |
| Which declaration a name reads | `LanguageRules::definition`: `java-extractor`; `go-extractor` binds its own edges; else the import graph |
| Marking | `extractor-runtime/src/pipeline/pass3/message_edges.rs`, `definitions.rs`, `placeholders.rs`, language-neutral |
| Marked links | `synthesizer`, `cli/src/messaging_links.rs` |
| Dropped links | `agentic/matcher/src/channel.rs`, `Sdg::drop_unresolved_messages` |
