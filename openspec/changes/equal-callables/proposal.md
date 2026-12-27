# Proposal

## Why

Functions are identified by the hash of their text. Two functions of equal text in one file, as in two classes with their own constants, had one identity: only one of them kept its statements, the calls of both were read in it, and a correct edge was lost or a target stayed unknown (#242).

## What Changes

- Functions of equal text in one file each have their own identity. It is made in one place for all extractors and parsers.
- A function without a twin in its file keeps the hash that it had, so stored code elements stay valid.
- The check for equal methods of anonymous classes is deleted. `is_in_one_class` stays: it is needed for local classes.

## Impact

- `statix`, `java-extractor`, `python-extractor`. In `synthesizer` only the order of two steps in the search for a callee, for run time. No matching rule changes, and no format.
- `cli` and `agentic` both change. The IMCG gets the functions that were missing, and their calls start at the right class.
