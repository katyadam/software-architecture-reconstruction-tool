## ADDED Requirements

### Requirement: Go loops over a list or map of texts
In Go code a `range` loop over a list or map literal with a text in it SHALL give the calls in its body one value for each element: for the value variable, for the key of a map, and for `urls[i]` with the key variable `i`. The literal can stand in the loop, in a local variable, or, with a url or path in it, in a variable of the package; in another file it SHALL hold texts only. An element without a known value SHALL be as unknown as the same expression outside of a loop. Branches, `break` and `continue` in the body SHALL NOT drop an element.

#### Scenario: List of urls
- **WHEN** a function runs `for _, u := range []string{"http://beta:8080/items", "http://gamma:8080/order"} { http.Get(u) }`
- **THEN** `beta` and `gamma` are linked

#### Scenario: List of bases
- **WHEN** the body is `u += "/items"; http.Get(u)` for the bases of `beta` and `gamma`
- **THEN** the targets are `http://beta:8080/items` and `http://gamma:8080/items`, and no other service is linked by the path

#### Scenario: Unknown element
- **WHEN** the list is `[]string{"http://beta:8080/items", os.Getenv("OTHER_URL")}`
- **THEN** `beta` is linked

#### Scenario: Nested loops
- **WHEN** a loop over two bases holds a loop over two paths
- **THEN** each of the four pairs is one target

### Requirement: Limit of elements
A loop SHALL follow at most 32 elements, or pairs of elements in nested loops. With more, the variables of the loop SHALL have no element as value.

#### Scenario: Deep nesting
- **WHEN** 60 loops over lists of 32 urls stand in each other
- **THEN** the extraction ends within 15 seconds

### Requirement: Changed Go lists are unknown
The elements of a list SHALL be unknown behind an assignment to one of them, an assignment of an expression that reads the list and is no `append`, and a call that gets the list, unless it is of `len`, `cap`, `append`, `fmt`, `log`, `sort` or `strings`. A list of the package SHALL be unknown if code of the package assigns it or an element, or takes its address. An `append` SHALL keep the known elements.

#### Scenario: Replaced element
- **WHEN** `urls[1] = id` stands before the loop over `urls`
- **THEN** no element is linked

#### Scenario: Appended element
- **WHEN** `urls = append(urls, id)` stands before the loop
- **THEN** the known elements are linked

### Requirement: Arguments of Go function literals
A parameter of type `string` of a function literal that is called where it stands SHALL have the value of its argument.

#### Scenario: Goroutine in a loop
- **WHEN** the body of the loop is `go func(target string) { http.Get(target) }(u)`
- **THEN** each element is linked
