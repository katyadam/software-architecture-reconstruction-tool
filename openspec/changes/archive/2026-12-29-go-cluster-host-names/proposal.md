# Proposal

## Why

- Go: `http.Get("http://" + beta + ".shop.svc/items")` with a parameter `beta` becomes `http://beta.shop.svc/items` and links only the service `beta`, although any service with the path is possible (rest of #279).

## What Changes

- The first label of a cluster name in Go becomes a hole, `{beta}.shop.svc`, if it is a name of the code and no string literal says otherwise. Then the path decides, as in Java and Python.
- A literal service stays limited, also with an unknown namespace, and also if a variable or an import has its name.

## Impact

- Only `go-extractor/src/extraction/literal_hosts.rs`. Both tools.
- Jev input can change: such a call has the hole in its url and more candidates.
