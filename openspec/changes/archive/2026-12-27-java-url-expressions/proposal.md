# Proposal

## Why

- A Java `switch` used as a value has no value, so a URL or topic from it gives no edge (#247).
- A URL variable that an anonymous class reads, and `getForObject(url = "..", ..)`, give no edge (#255).
- `URI.create(helper())`, `new URI(..)`, `new URL(..)`, `UriComponentsBuilder` and `concat` give no edge (#285).
- A topic helper that is statically imported, or that returns `null` on one path, gives no edge (#300).

## What Changes

- A `switch` with values has the values of its cases, in all three forms: `case 1 -> a;`, blocks with `yield`, and `case 1: yield a;`.
- A method of an anonymous class sees the variables of the method around it, unless the class has its own of that name.
- An assignment has the assigned value, and an address or a URL builder has the text that it is made of.
- A call without a receiver also finds statically imported methods. `return null` is no text and does not discard the other returns.

## Impact

- `java-extractor` and the Java part of `statix`; one line in the evaluator of `statix`. `cli` uses the same extraction and gets the same values.
- The text of such arguments changes, so the input of Jev can change.
