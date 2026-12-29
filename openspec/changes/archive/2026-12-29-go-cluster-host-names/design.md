# Design

## Rule

A host is a cluster name if its third label is `svc`. Its first label, the service, has no value if both hold:
1. It is an identifier or the name of an environment variable in the Go code of the project.
2. No string literal, and no url in one, starts with it as a whole label: `"beta"`, `"beta.shop.svc"`, `"http://beta.%s.svc"`. Import paths, tags of fields and the name that `Getenv` or `LookupEnv` reads do not count.

A value of a constant, variable, helper, caller or default is itself such a literal, so (2) keeps it. The namespace is never looked at.

## Decisions

- **A hole, not a dot.** PR 393 marks known hosts. Here the mark is on the unknown ones: a doubt keeps the result of today, and `limiting_host` needs no change, because it already reads `{` as unknown. The hole is written after all evaluation, so no later pass replaces the name in it.
- **Text of the whole project, not of one call.** The call no longer knows where its text comes from. So a literal `"beta"` anywhere keeps the limit, also if it is something else, such as a key.
- **Plain hosts stay out.** `http://%s:8080/items` with a parameter `beta` still links only `beta`. A known host also allows a path with a prefix that the endpoint does not show; plain names are the usual form in Go, so edges that are right by the name of a variable would be lost. The same holds for cluster names, where the edge to `beta` is a guess by the name: `http://{beta}.shop.svc/v2/items` does not reach `/items`, as in Python.

## Limits

- A label that is only partly a name, `beta + "-api.shop.svc"`, reads as the service `beta-api`.
- A service put together from several literals, `"order" + "service"`, becomes a hole if the code also has an identifier `orderservice`.
- A namespace with a dot or a call, `beta.%s.svc` with `c.region`, is not read as a cluster name, as before.

## Placement

All in `go-extractor/src/extraction/literal_hosts.rs`, which already reads the evidence for hosts with a dot.
