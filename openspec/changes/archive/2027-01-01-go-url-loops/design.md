# Design

## Placement

- `go-extractor/src/extraction/call_statements/tables.rs`: the elements of a list or map, and the code that changes them.
- `call_statements/paths.rs`: one path for each element, merged for each element only.
- `package_constants.rs`, `changed_variables.rs`, `struct_types.rs`: lists of urls of the package.

## Decisions

- The paths of `go-branch-values` hold the values: an element is one more choice on a path, so nested loops, branches and copies need no rule of their own.
- The list is parsed from its source, which also exists for lists of other files.
- At most 32 elements, or pairs in nested loops, as in Java and Python. Those of more are as unknown as before.
- Whether a list can change is asked of the whole function, without the order of the statements. This loses lists that are replaced behind a change, and needs no value for "changed" on the paths, which merging would overwrite.
- A package list counts only with a url or path in it: for those alone the code that changes them is searched, and lists of topics stay as they are.
