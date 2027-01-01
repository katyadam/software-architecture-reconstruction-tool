# Design

## Placement

- `go-extractor/src/extraction/project_types/given_fields/given_parameters.rs`: the callers of a request and what they pass.
- `call_statements/mod.rs`: marks around the names of parameters, on demand.
- `project_types/project.rs`: where each name stands in the code of a file, so that many callers stay fast, and so that a field, a comment or a text with the name of the function is no use of it.
- `extractor-runtime/src/pipeline/pass3/callers/call_sites.rs`: no search for callers in a language whose extraction gives all values (`reads_project_constants`).

## Decisions

- The search for callers is the one that the bases of clients and the reverse proxies use (`calls_around`, `with_callers`): package and type decide, tests do not count, at most four functions. No third one.
- The text of a request is evaluated again with marks where its parameters stand. So appends, copies, branches, blocks and shadowing need no rule of their own, and `c.url + path` keeps the border between its parts.
- The arguments of one call are filled in together, from one path of its function, so base and path never come from two calls.
- `LanguageRules::passed_arguments` is not used: after extraction a Go target is text without borders, where `c.url + path` is `c.urlpath` and the path `/items` looks like a variable.
- Calls from other packages are left out: several programs can share a package, each with its own values.
- An argument with a field of the caller in its host is unknown if the field is: its name must not be read as a field of the called type.
- Calls in functions that no code can call do not count.
- A recursive call that passes its parameter on adds nothing.
