# calls-in-java-loops Specification

## Purpose
Finds the requests that Java code sends for each url of a list that the file tells.

## Requirements

### Requirement: Java requests for each url of a known list
The variable of an enhanced `for`, or of a lambda with one parameter in `forEach`, SHALL have the text of each element of the list. The list SHALL be an array, `List.of`, `Set.of` or `Arrays.asList`, or a variable around the loop that only ever holds it.

#### Scenario: Lambda over a constant
- **WHEN** `LIST = List.of("http://a/x", "http://b/x")` is a private constant and a method runs `LIST.forEach(url -> rest.delete(url, id))`
- **THEN** REST calls to `http://a/x` and `http://b/x` are reported

#### Scenario: Local variable
- **WHEN** a method runs `for (String host : List.of("http://a", "http://b")) { String url = host + "/x"; rest.delete(url); }`
- **THEN** REST calls to `http://a/x` and `http://b/x` are reported

### Requirement: Java lists that are not sure
The variable SHALL stay unknown if the list has more than 32 elements, if the file does not tell the text of each element, if one is no url with `://` or is one on `localhost`, or if code or configuration can change the list.

#### Scenario: Unknown element
- **WHEN** a loop runs over `List.of("http://a", load())` and calls `rest.delete(host + "/x")`
- **THEN** the only target is `{host}/x`

#### Scenario: List of another method
- **WHEN** a method loops over the inherited field `urls` and another method has a local variable `urls = List.of("http://a")`
- **THEN** the loop gives no known target

### Requirement: Java loop variables that are more than the start of a url
The variable SHALL stay unknown unless each use of it starts the url of a request with a known HTTP method or stands in a log call.

#### Scenario: Chosen HTTP method
- **WHEN** `HttpMethod m = f ? HttpMethod.PUT : HttpMethod.POST` and a loop over two urls calls `rest.exchange(host + "/x", m, null, X.class)`
- **THEN** PUT and POST `{host}/x` are reported, as without the known list

#### Scenario: Url in the path of another one
- **WHEN** a loop over two urls calls `rest.delete("http://c/x/" + url)`
- **THEN** the only target is `http://c/x/{url}`

#### Scenario: Message key
- **WHEN** `x` is `"a"` or `"b"` and a loop over two urls runs `rabbit.convertAndSend(x, url, m)`
- **THEN** the messages to the exchanges `a` and `b` are reported, as without the known list

### Requirement: Size of concatenated texts
The right side of a `+` with more than 10,000 parts SHALL be unknown.

#### Scenario: Doubled 40 times
- **WHEN** a method has 40 lines like `String b = a + a;`, each with the variable of the line before
- **THEN** the evaluation ends within 30 seconds
