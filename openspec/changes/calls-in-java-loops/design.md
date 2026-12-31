# Design

## Decisions

- **A value, not a copy of the call.** The variable gets all elements as its possible values, like a choice. So the url can be built from it in any way: concatenation, local variables, `URI.create`, an own method that sends the request.
- **Known lists.** `List.of`, `Set.of`, `Stream.of`, `Arrays.asList` or an array, also in a constant, a field or a local variable, and `.stream()` or `Arrays.stream(..)` of it. The rule is that of the RabbitMQ bindings (#410), moved to a neutral place.
- **The variable must be the one that the loop sees.** Its declaration stands in a block or class body around the loop. A list of the same name in another method or class says nothing about an inherited one.
- **Not known.** A list that the file sets twice, changes with `set` or `replaceAll`, or gets from an annotation or a parameter; a field that is neither private nor final; a class whose settings fill the field; the result of another method, such as `filter`.
- **All elements or none.** Each must be a text in the file. Known elements beside an unknown one would hide the call to the unknown host, which the path alone can still find.
- **Only urls, with `://`.** Paths, names and message keys stay unknown: two variables with several values each would mix elements that never meet, or hide each other in a message.
- **Not in a file that chooses an HTTP method** (`HttpMethod m = f ? GET : DELETE`). With several urls and several methods it is not known which belong together, and the calls would get lost.
- **Not in a file that sends a message whose exchange and routing key can both have several values.** The exchanges would get lost, for the same reason.
- **Not if one text has the variable twice** (`u + "/x?from=" + u`, `String.format("%s/x?from=%s", u, u)`): each place would get every element.
- **Growth.** Lists over 32 elements count as unknown, as in Python. Nested loops multiply only up to the 256 urls that one call can have.

## Placement

- Values of variables and elements of lists: `java-extractor/src/extraction/loops/declared_values.rs`.
- Elements to loops and lambdas: `java-extractor/src/extraction/loops/passed_elements.rs`.

## Limits

- Method references (`LIST.forEach(this::call)`), `Map.of(..).forEach((key, url) -> ..)`, constants of other classes, elements from a method or a setting.
- A list of paths or service names, also inside a loop over urls.
- Constants of other classes as exchange and key (`Names.EXCHANGE`, `Names.KEY`) count as open: that file gets no elements.
- A part of the url in another variable (`String q = "?from=" + u; rest.delete(u + q)`) can mix the elements behind the host.
- An array that a method gets and changes counts as known.
