# Proposal

## Why

- A Java HTTP call is missed if its url is an element of a list: `LIST.forEach(url -> rest.delete(url, id))` (issue #412, the rest).

## What Changes

- The variable of a loop or a lambda over a list of urls that the file tells for sure has the value of each element, where it only starts the urls of requests.
- A text that a method doubles again and again no longer fills the memory (`statix`, all languages).
- No new matching rule.

## Impact

- `java-extractor`: new folder `extraction/loops/`, which also gets the known lists of the RabbitMQ bindings. Both tools.
- Jev input can change: some calls have known urls now.
