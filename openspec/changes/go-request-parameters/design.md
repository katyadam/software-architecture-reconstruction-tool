# Design

## Placement

- `go-extractor/src/extraction/project_types/given_fields/given_parameters.rs`: the callers of a request and what they pass.
- `call_statements/mod.rs`: marks around the names of parameters, on demand.
- `project_types/project.rs`: calls of a file by name, so that many callers stay fast.
- `go-extractor/src/language_rules.rs`: no calls for the shared lookup, since extraction has followed them.

## Decisions

- The search for callers is the one that the bases of clients and the reverse proxies use (`calls_around`, `with_callers`): package and type decide, tests do not count, at most four functions. No third one.
- The text of a request is evaluated again with marks where its parameters stand. So appends, copies, branches, blocks and shadowing need no rule of their own, and `c.url + path` keeps the border between its parts.
- The arguments of one call are filled in together, from one path of its function, so base and path never come from two calls.
- `LanguageRules::passed_arguments` is not used: after extraction a Go target is text without borders, where `c.url + path` is `c.urlpath` and the path `/items` looks like a variable.
- Calls from other packages are left out: several programs can share a package, each with its own values.
- A recursive call that passes its parameter on adds nothing.
