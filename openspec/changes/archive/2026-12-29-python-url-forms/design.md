# Design

## Decisions

- **As the f-string.** `base + "/x"` links what `f"{base}/x"` links: with a path that several services have, all of them.
- **The hole is for the value at the `+`.** It is written `{name()}`, which no later value of the name and no name of a caller fills. Fields of `self` and environment lookups keep their form.
- **A known value counts alone** beside an unknown one of the same name, as in f-strings.
- **Numbers are no texts.** `page + 1` stays unknown. So does a `+` without any known text.
- **Topics stay exact.** A message destination with an unknown part has no value.
- **Run time.** The values of nested branches are collected in one pass; before, each level compared all of them again.

## Placement

`statix`: `text_calls.rs` (the hole), `helper_text.rs` (what a text is), `symbolic/` (the `+`, the argument of a call).

## Known limits

- `d.get(key)` of a dictionary with `key = ns + "/items"` counts as a call, as it does with an f-string.
- `base + path` of two names in the argument itself: an unknown `base` is still written as the text `base`.
- An f-string takes a later value of its name: `u = f"{b}/x"; b = ".."; get(u)`.
