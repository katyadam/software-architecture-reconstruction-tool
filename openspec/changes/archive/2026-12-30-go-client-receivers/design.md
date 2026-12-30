# Design

## Rule

`x.Verb(url)` is a request if the type of `x`, or a type embedded in it, the nearest first, is
- `Client` of `net/http`, or `http.DefaultClient`,
- `Client`, `Request` or the result of `New..()` of resty or `go-retryablehttp`. A call of `R`, `New..`, `Set..`, `Add..`, `With..`, `Enable..` or `Disable..` on it gives a client again: `c.R().SetBody(b).Put(url)`. `c.Header().Get(..)` reads a header,
- an interface whose method `Verb` takes a string first and gives an `http.Response`.

A method of the project with the name of the verb ends the search: it can add something to the url, or do something else. Then, and for every type that is not known, the rule by the name of the variable stays as it was.

The type comes from the declaration of a variable, parameter, field, package variable or result, also in another package of the project.

## Decisions

- **Only the positive side.** A known other type, as of a cache called `client`, still counts by its name. Leaving it out needs its own decision: for libraries it takes a list of words.
- **One place for types.** `project_types` did this for reverse proxies. It now also gives types of libraries, embedded types and results of methods; the reverse proxies still ask only for structs of the project.
- **`members` holds embedded types and interface methods.** Not `supertypes`: Java code reads that of all files. Collected with the other declarations of a file. Searching the syntax tree again for each type was quadratic (2000 types in a file: 1.8 s instead of 0.3 s).
- **A type is worked out once** per block, receiver text and last declaration of the variable. Else 2000 calls in one function took twice the time.
- **Only files with a candidate are parsed again,** and `result.Get(0)` of a mock is none. Else projects with many mocks were 8-12 % slower.
- **No `DoRequestStrategy`.** It returned nothing for `http.NewRequest(..)`, inline or in a variable. With an alias (`nh.NewRequest`) it only repeated the call that `NewRequest` had given. Fixtures `ff_*_do_*` have each form: inline, variable, field, package variable, alias, context, helper in the same and in another file.

## Limits

- Of the packages themselves only `Get`, `Head`, `Post` and `PostForm`: `http.Delete` is no function of `net/http`, but a variable or another package.
- No generic struct (`Api[T]`), type alias (`type web = http.Client`), type assertion, element of a list or map, or client from a type parameter.
- A project method called like a verb that sends the request itself counts only by name, and the url it adds is not known.
- The base url of a client, `resty.New().SetBaseURL(u)`, is not read, so the path alone decides, as before for a client with a usual name.
- A function field `Get`, or an embedded type of an unknown library with a method `Get`, does not hide the client that is embedded beside or below it.
- An interface method `Get(url, token string)` has no type at its first parameter and is not recognized.
- A request whose url is a parameter of a helper gives no edge, as before.
- A known type that is no HTTP client counts by its name, as before.

## Placement

- `go-extractor/src/extraction/client_receivers.rs`: what is a client, and the calls of a file on one.
- `go-extractor/src/extraction/project_types/`: types of expressions, embedded types, methods.
- `go-extractor/src/extraction/struct_types.rs`: embedded types and interface methods of a file.
- `go-extractor/src/extraction/identify.rs`: reads the result, keeps the name rule.
