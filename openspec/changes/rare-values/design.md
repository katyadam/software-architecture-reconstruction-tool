# Design

## Errors inside a `try`

Before, a branch that throws inside a `try` counted as one that goes on, if the handler goes on. So its values also stood behind the `try` where the handler had replaced them, and were gone where the `try` replaced them later.

Now such a branch ends the way through the `try`. The statements on the way to each `throw` stand before the handler, as one alternative beside the way from before the `try`, since each call in it can fail. This is done on the statements, so the path to a call and the body of a helper use the same code.

- A `return` in a helper is a way, too: its value can fail.
- A `raise` in the `else` of a `try` leads to no handler of it, but to one around it.
- An error in an inner `try` can be one that its handler does not take: the types of errors are not compared. So its values reach the outer handler both through the inner one and past it. If the inner handler takes the error after all, one of them is wrong.
- A `finally` behind the inner `try` runs before the outer handler.
- Topics count only if all their values are known. There a handler without an effect is left out, as before, because the unknown value from before the `try` would hide the known one. So `t = "a"; raise` before `t = "b"` still gives only `b` for a topic.
- An assignment before a call that may fail, without a `raise`, is no way. That was so before.

## `abort`

`flask`, `flask_restful`, `flask_restx` and `werkzeug.exceptions` have an `abort` that always raises. The import can be at the top or in the function, also with `as`; the nearest binding of the name counts. An own `abort`, one of another module and `x.abort()` do not count. The name must contain `abort`, so `import abort as stop` is not found.

## Empty texts behind a host

The evaluator dropped each early `return ""`, in Java also the last one, as `"" + "/items"` is a path without a host and links every service that serves it. So `return ""` as "no URL" is what this protects. It also dropped `""` as an optional end of a URL, where it is a real value.

Now `""` stays if all other texts of the helper are paths that start with `/`. A text like `beta` or `beta/api` can be a host: `"http://" + find(n)` would get an empty one, so there nothing changes.

## Empty texts as a host: not solved

`find(n) + "/items"` where `find` returns a URL or `""` still links every service with `/items`, if the `return ""` is the last one (Python) or in an `else`. Dropping `""` was built in two ways and taken back, as each lost correct edges that the fixtures now hold:

- At the `return`: `find(n) or DEFAULT` lost the default, and `proxy(n) + "http://beta/items"` lost the direct call.
- At the `+`: a client with a base URL of its own (`httpx.Client(base_url=..)`, `WebClient.create(..)`) sends `"" + "/items"` to that base. The tool does not read this base, so the path is its only evidence, and the edge was lost.

It needs to be known whether the client of a call can have a base. `RestCall` would have to tell that, from the identification of calls in both extractors.

## Module constants

`BASE = find()` with two `return`s needs several values for one constant. The module pass keeps one text per name, and imports, `module.NAME`, route prefixes, attributes and topics read it. It would need a second value type there and a second evaluation of each module, for a rare form. Reproduced in the fixture `dz.py`, not solved.

## Placement

| Piece | File |
|---|---|
| Ways to a handler | `statix/src/handlers.rs` |
| `abort` and other exits | `statix/src/python/exits.rs` |
| Empty texts | `statix/src/symbolic/values.rs`, `branches.rs` |
