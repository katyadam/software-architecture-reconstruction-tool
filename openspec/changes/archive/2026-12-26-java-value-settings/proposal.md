# Proposal

## Why

A Java field or parameter with `@Value("${key}")` had no value in URLs (#298), and in message destinations only where the whole topic was a field of that name (#201). So a call to `base + "/items"` was linked to each service with that path, and a topic built from a setting to none, or to one with the name of the variable.

## What Changes

- A field or parameter with `@Value` has the value of its setting in the module of its file, like a field with a literal. The existing evaluation of concatenations, locals, helpers and wrappers uses it.
- A field that a constructor or setter fills once from such parameters and literals has their value too.
- A setting without a known value stays unresolved. Its key is no destination.
- A library gets the values that all services using it agree on. If they differ, the setting has no value.
- The replacement of names by placeholders in each message strategy is gone.

## A host that tells no service

`http://localhost:8081` and `https://api.example.com` say where a local run or the world finds a service. With them as values a call found by its path today would lose its edge. So such a setting stays unresolved in expressions. A bare name like `shop.orders.eu` can be a topic and is bound.

## Secrets

The output, and with it the input of an external model, contains URLs and destinations. So a setting whose key names a secret is never resolved, and URLs lose their user information. The rule goes by the key. One that names a channel or an address, like `kafka.topic.password-reset` or `token.service.url`, is no secret. A secret in the path of a URL (`slack.webhook.url`) is not covered.

## Capabilities

### New Capabilities
- `java-settings`: values of Spring settings in Java code.

### Modified Capabilities
- `message-destinations`: an unresolved placeholder keeps its source text.

## Impact

- Both tools, Java projects with Spring.
- Not covered: `@ConfigurationProperties`, `Environment.getProperty`, Spring expressions, services without a build file, the inherited field of a class in another file, a field that is assigned more than once, a field as argument of a REST wrapper (also with a literal), keys of the framework (`spring.*`, `server.*`, `management.*`) in libraries, and secrets in literals of the source code.
- A message destination that is just a field with `@Value` still gets the setting if other code assigns the field, as before.

## Placement

| Piece | File |
|---|---|
| Settings of fields and parameters, and their binding | `java-extractor/src/extraction/spring_values.rs` |
| Values for libraries | `java-extractor/src/extraction/properties/libraries.rs` (new) |
| `DeclaredTypes.settings` | `models/src/ir/syntax.rs` |
| Secrets | `models/src/placeholders/secrets.rs` (new) |
| Call of the binding, unresolved placeholders | `extractor-runtime/src/pipeline/placeholders.rs` |
