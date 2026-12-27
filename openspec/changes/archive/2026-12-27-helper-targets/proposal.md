# Proposal

## Why

A helper call in a Java or Python URL took its target by two rules, and both were wrong in places:

1. Through a local variable and in the body of a helper only the name and the number of arguments counted. A method of an unrelated class or a function that hides behind a library import gave a false edge, and an interface that sorts before its implementation hid it (#286).
2. Inside the URL argument a stricter check dropped overloads, `var` objects and `find(n) + "items"` (#287).

## What Changes

- One rule for all places comes first: the binder that already chose the targets of topics and HTTP methods.
- A call that surely runs nothing of the project gets no method of the project.
- What cannot be told is resolved as before.

## Impact

- `java-extractor`, `python-extractor`, `statix`; the use of the binder in `extractor-runtime`.
- `cli` and `agentic` both change. No matching rule changes.
