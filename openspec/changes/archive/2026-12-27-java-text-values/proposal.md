# Proposal

## Why

- A Java URL or topic built with `StringBuilder` or `StringBuffer` gives no edge (#207).
- A topic in `f ? "a" : "b"`, `String.valueOf(..)`, `String.format("a")`, `.trim()` and the like gives no edge, and neither does a URL in most of these forms (#209).
- `x.toString()` takes the text of any project class that has a `toString()`, so URLs hold text that is never sent (#215).

## What Changes

- A local builder that the code only appends to is a variable that holds its text. The text of any other builder is unknown.
- `a ? b : c` has both values. `String.valueOf`, `trim`, `strip`, `intern` and `toString` of a text give that text.
- `toString`, `hashCode`, `equals` and `clone` run the method of a project class only if the receiver has its type.

## Impact

- `java-extractor` and the Java part of `statix`; the evaluator of `statix` gets one question to the matcher of the language. `cli` uses the same extraction and gets the same values.
