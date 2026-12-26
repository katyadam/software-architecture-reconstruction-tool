# Proposal

## Why

`HttpMethod m = HttpMethod.GET; rest.exchange("http://beta:8080/items", m, null, String.class);` gave no edge, nor did a method that callers pass (`call(HttpMethod method, String url)`). The method came from the source text of the 2nd argument, which had to contain `get`, `post`, ... No step evaluated it (#315).

## What Changes

- The HTTP method of `exchange` and `execute` is evaluated: local variables, constants, fields, constructor arguments, helper methods, `HttpMethod.valueOf(..)` and the values that callers pass. Each caller gives its own method together with its own URL.
- Where it is not known which method belongs to which URL, the method is unknown.
- An unknown method stays what it is today: the method that the source text mentions, or no call.

## Impact

- `java-extractor` (identification, sure values), `extractor-runtime` (pass 3). `cli` and `agentic` both change, without a new matching rule.
