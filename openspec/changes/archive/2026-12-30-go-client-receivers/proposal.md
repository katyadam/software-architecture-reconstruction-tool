# Proposal

## Why

- Go: a call like `c.Get(url)` counts as an HTTP request only if the variable has a name such as `client`. `c.http.Get`, `c.hc.Post` and a struct with an embedded `*http.Client` give no call.
- `Head`, `PostForm` and the `Put`, `Patch`, `Delete`, `Options` of resty give no call with any name.

## What Changes

- The type of the receiver finds the client: `http.Client` of `net/http`, the client and request of resty and `go-retryablehttp`, a struct that embeds one, and an interface with `Get(url string) (*http.Response, error)`.
- The missing verbs count for such a client and for the functions of the packages.
- If the type is not known to be a client, the name decides as before, for `Get` and `Post`.
- `DoRequestStrategy` goes: `http.NewRequest` counts where it is written, so with an import alias the call was counted twice.

## Impact

- `go-extractor`: new `client_receivers.rs`; the types of Go values, so far only for reverse proxies, are shared in `project_types`. Both tools.
- `models`: `DeclaredTypes` of a file gets the client calls; `supertypes` is also filled for Go.
- Jev input can change: there are more calls.
