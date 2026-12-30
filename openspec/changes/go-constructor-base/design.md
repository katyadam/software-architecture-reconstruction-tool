# Design

## Rule

`c.url` in the arguments of a request is a field. Its struct is made by literals (`&client{url: u}`), and its field is set by assignments (`c.url = u`), in the package and in those that import it. If the value is a parameter, each caller of the function gives one, also through several functions. The request counts once for each different set of values.

- Fields that one literal or one function gives belong together: `newClient(b, "/items")` and `newClient(g, "/orders")` give `b/items` and `g/orders`, never `b/orders`.
- A request made in two ways with two urls links both.
- If one of the ways is not known (`os.Args[1]`, a constructor passed as a value or called on another type or an interface), the request with the unknown base stays beside the known ones.

## Decisions

- **The text replaces the name of the field in the evaluated argument.** `Sprintf`, branches and variables are evaluated already. The first version evaluated the function again with the values in scope; then a field without a value took the text of another one with the same last name.
- **Env files of a developer.** `app.env` with `http://localhost:8082` won over `http://customer:8082` of the compose file. That hid behind the unknown field. Now an address of the own machine in an env file ranks after other values in scope, as example files do.
- **An address of this machine is unknown.** `http://localhost:8080` does not tell the service.
- **Values from two directories are unknown.** Two programs can share a client, and shared code belongs to each service that imports it. A mix would link both programs to both services.
- **Files `_test.go` give no value.** What only a test does, the program does not.
- **`c.url + path` with a `path` that has no value stays as it was.** So does a text such as `beta:8080`, of `url.URL{Host: ..}`, at the start: it is no url.
- **At most 64 ways** for a struct. With more its fields stay unknown. The ways are worked out once for a struct and its fields: 4000 methods of one client take 0.8 s (0.7 s before).
- **The values come from `reverse_proxies/values.rs`,** which reads them for proxies: literals, constants, environment, config fields and parameters.

## Limits

- An url or path that is passed to a method or function (`c.do("/items")`) is not read. It needs one request for each caller.
- No `SetBaseURL` of resty, literal without field names, `*url.URL`, generic struct, or helper with several results (`env("URL", "http://localhost")`).
- Two fields in one url that two literals or two functions give are not combined.
- `c.url + "items"` with a base that ends in `/`, and one variable name for two types in one function, stay as they were.
- `TrimSuffix(c.url, "/")` in the request itself, `"http://" + c.host + ".shop"`, and `c.url + "/items:batch"` with a base from the environment stay as they were.
- `yaml.Unmarshal(b, &conf)` with the client inside `conf` is not seen as an unknown value beside known ones.
- An environment variable that a caller in another folder reads has the value for the file with the request. If that lies in no service and services differ, it is the merged value, as for a direct lookup there.
- With an object that has several values in another argument, the url can stay unknown.
- The receiver does not tell which object it is: a method that is called on one of two clients links both.

## Placement

- `go-extractor/src/extraction/project_types/given_fields.rs`: the rule.
- `go-extractor/src/extraction/client_receivers.rs`: calls it with the calls on clients.
- `env-scraper/src/scoped.rs`: the rank of local addresses.
- `go-extractor/src/extraction/project_types/project.rs`: other uses of a function, the cache.
