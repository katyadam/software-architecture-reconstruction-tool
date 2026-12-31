# Proposal

## Why

- Go requests whose url comes from local variables get a wrong target: `url += "/items"` drops the host and links each service with that path, a loop over a list of urls gives no request, and a variable `items` is looked up again in the path `/items`.

## What Changes

- An append to a text (`url += "/items"`, `url = url + "/items"`, `fmt.Sprintf("%s/items", url)`) keeps the text before it. In a branch both values count. In a loop the rest is unknown.
- A loop over a list of urls or paths gives one request for each element.
- The values of variables are not looked up again in a target that already has them.
- No new matching rule.

## Impact

- `go-extractor`, for both tools; one constant of `statix` is public.
- Jev input can change: some Go requests have a known target now, and others are new.
