# Proposal

## Why

Go clients keep their base url in a field: `&client{url: url}` in a constructor, `c.url + "/items"` in a method. The value does not reach the call. Then only the path decides, so every service with that path is linked, or none if the whole url is the field.

## What Changes

- A request that reads a string field gets the values that literals, assignments and constructors give the field, one request for each way to make the struct.
- A value that is not known stays unknown, and the path decides as before.
- An address of the own machine in an env file no longer hides the value of the compose file, in any language.
- A generic receiver `(s *Store[K, V])` gives the method the type `Store`, not `V]`.

## Impact

- `go-extractor`, and one rank in `env-scraper`. Both tools.
- Jev input can change: urls that had an unknown base get a value.
