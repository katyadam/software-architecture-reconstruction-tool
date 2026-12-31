# Design

## Decisions

- **A value, not a copy of the call.** The variable gets all elements as its possible values, like a choice.
- **Only where the variable starts the url of a request.** Every use of its name in the method, also behind the loop, must be the start of the first argument of a `RestTemplate`, `RestOperations` or `WebClient` call whose HTTP method is known, a local variable that is used in the same way, or an argument of `log`, `logger` or `System.out`. Several values at any other place can mix with others or hide what is known without them: in a path (`"http://a/x/" + url`), twice in one text, as a message key, as an argument of another class, beside an HTTP method that the code chooses. There the variable stays unknown, as before.
- **Known lists.** `List.of`, `Set.of`, `Arrays.asList` or an array, also in a constant, a field or a local variable. The rule is that of the RabbitMQ bindings (#410), moved to a neutral place.
- **The variable must be the one that the loop sees.** Its declaration stands in a block or class body around the loop, with no other class between them, which could inherit a list with that name. A list of the same name in another method or class says nothing about an inherited one.
- **Not known.** A list that the file sets twice, changes with `set` or `replaceAll`, or gets from an annotation or a parameter; a field that is neither private nor final; a class whose settings fill the field; the result of another method.
- **All elements or none.** Each must be a text in the file with `://`, and not on `localhost`, which names no service. Known elements beside an unknown one would hide the call to the unknown host, which the path alone can still find.
- **Growth.** Lists over 32 elements count as unknown, as in Python. Nested loops multiply only up to the 256 urls that one call can have. A `+` with more than 10,000 parts keeps only its left side, its end is unknown: `b = a + a; c = b + b; ..` doubled the text with each line, also without a loop.

## Placement

- Values of variables and elements of lists: `java-extractor/src/extraction/loops/declared_values.rs`.
- Elements to loops and lambdas: `java-extractor/src/extraction/loops/passed_elements.rs`.
- Where the variable stands: `java-extractor/src/extraction/loops/url_starts.rs`.
- Largest `+`: `statix/src/symbolic/values.rs`.

## Limits

- An own method that sends the request (`for (String url : LIST) call(url);`), method references (`LIST.forEach(this::call)`), streams (`LIST.stream().map(..)`), `Map.of(..).forEach((key, url) -> ..)`, `String.format`.
- A use of the variable besides the request and a log, such as `results.put(url, ..)` or `url.isEmpty()`.
- Lists of paths or service names, constants of other classes, elements from a method or a setting, two lists with the same name in one file.
- An array that a method gets and changes counts as known.
- A project class with the name `RestTemplate`, or a project object called `log`, is not told apart.
- Two operands of one url that depend on each other (`first ? "/a" : "/b"`) give each pair, as for any choice.
