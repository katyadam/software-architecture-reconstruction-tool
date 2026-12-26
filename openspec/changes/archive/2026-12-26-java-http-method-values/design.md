# Design

## Decisions

- **The URL evaluation stays as it is.** An earlier attempt made `HttpMethod.GET` the text `GET` everywhere. That changed which overload a URL helper call reaches, and lost edges. Here only the evaluation for values that have to be sure (`exact`, made for message destinations) reads HTTP methods.
- **Method and URL at once.** Only a call whose 2nd argument is no literal gets this second evaluation: the same steps as for a URL, with callers and objects, and the method read from the names at the call. A file without such a call is not opened again.
- **One method for all results:** the URLs come from the normal evaluation, with this method. **Several:** the pairs of the sure evaluation count, and a method that the source mentions only for the URLs without a known one.
- **Which belong together.** Different callers and objects are different evaluations. Within one, several methods count only if all are known, the URL has one value and neither a caller nor the object gave a value, as that can decide on the branch. The same holds for two arguments of a caller that both have several values. Otherwise the method is unknown.
- **Helpers with branches** that return an `HttpMethod`, or its text for `HttpMethod.valueOf(..)`, give none: the argument can decide. Helpers of message destinations keep all their values.
- **Constants** only through their declaration. A name that is found by its name alone can be the constant of an unrelated class.
- **Unknown method.** Today such a call is dropped, unless its source text or type mentions a method (`valueOf(request.getMethod())`), which then counts. Both stay: linking by path alone would give new false edges, and dropping the guess would lose edges.

## Known limits

Pairs that only the branch tells, `b ? HttpMethod.GET : HttpMethod.PUT` in a variable, a statically imported `GET` in a variable, constants in initializers outside of methods, a method name given only in the constants file. If two methods are known but the URL only by name, the URL stays open.

## Placement

| Piece | File |
|---|---|
| What names an HTTP method | `java-extractor/src/extraction/calls/http_methods.rs` (new) |
| Methods and constants bound for sure values | `java-extractor/src/extraction/calls/helper_calls.rs` |
| Which argument is open | `java-extractor/src/extraction/restcalls/identification/rest_template.rs` |
| Methods with their URLs, language-neutral | `extractor-runtime/src/pipeline/pass3/http_methods.rs` (new) |
