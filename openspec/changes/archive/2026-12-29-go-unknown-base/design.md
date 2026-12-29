# Design

## Rule

The base is the text of the target before its first `/`, if it starts like a name and has neither a scheme nor a hole. It becomes a hole if both hold:
1. It cannot come from a string literal of the Go code: no literal has it as its first word (`"u"`, `"u/a"`, `"u%s"`) and, unless it is a name, none is its start (`"item-"` for `item-id`).
2. A word of the path can come from a literal and is no version. Else nothing is known, and Java and Python give no edge either.

A name is one whose parts are identifiers of the code: `u`, `c.base`, also before `(` or `[`: `base()`, `c.urls["b"]`. A literal that is one word counts only where it can be a part of a URL, not as a key, an index or an argument of a function like `log.Println`. The name of a variable that `Getenv` or `LookupEnv` reads is never a literal of a URL.

## Decisions

- **Late, on the text, as for cluster hosts (#279).** Assignments keep evaluated text without quotes, so the call no longer knows what was a literal. A hole written during evaluation stopped later passes from filling in a value. After identification the only later pass is the uri generator; it drops the braces if the start of the base got a value, for example from the deployment: `{HOST:80}/items` -> `http://beta:80/items`. The substitution of external constants (`models/src/substitute.rs`) does the same for a url.
- **The words are collected with the other elements of a file,** not from the files on disk as for hosts: a second parse cost up to 15 % on small projects, and files uploaded to the `extractor-runtime` service are not on disk.
- **A doubt keeps the result of today.**
- **Only the base.** Names in the path stay bare text, also with a known host.
- **The hole is one segment:** `/`, `?` and `#` in it become `_`.

## Limits

- `u + path` has no separator in the text (`upath`), so a wrapper `get(path)` that adds the base still gives no edge.
- `url.JoinPath(u, "items")` and `u.JoinPath("items").String()` are not evaluated, with a known base neither.
- `u + "/" + items` becomes `{u}/items` if a literal of the code also has the word `items`.
- A value that a constructor or a caller passes is not looked up: `newClient("http://beta:8080")` links every service with the path.
- `client.Get(key + "/items")` counts as an HTTP call by the name `client`, also for a cache client. It now links like any other, as in Python.


- `u + ":80/items"` stays bare if a literal of the code is a start of `u`, and so does `os.Getenv(KEY) + "/items"` if the constant `KEY` is replaced by its value, which is a literal. Neither had a link before.

## Placement

- `go-extractor/src/extraction/unknown_bases.rs`: rule and evidence.
- `go-extractor/src/extraction/restcalls/evaluation/uri_generator.rs`: late value for the hole.
- `models/src/ir/syntax.rs`: the words of a file, `UrlWords`.
- `extractor-runtime`: only the new name of the extractor function that it calls.
