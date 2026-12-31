# calls-in-java-loops Specification

## ADDED Requirements

### Requirement: Java calls that run for each url of a known list
The variable of an enhanced `for`, or of a lambda with one parameter in `forEach`, `forEachOrdered`, `map`, `flatMap` or `peek`, SHALL have the text of each element of the list. The list SHALL be an array, `List.of`, `Set.of`, `Stream.of` or `Arrays.asList`, a stream of it, or a variable around the loop that only ever holds it.

#### Scenario: Lambda over a constant
- **WHEN** `LIST = List.of("http://a/x", "http://b/x")` is a private constant and a method runs `LIST.forEach(url -> rest.delete(url, id))`
- **THEN** REST calls to `http://a/x` and `http://b/x` are reported

#### Scenario: Own method
- **WHEN** a method runs `for (String url : LIST) call(url);` and `call(String url)` sends `rest.delete(url)`
- **THEN** `call` has the targets `http://a/x` and `http://b/x`

### Requirement: Java lists that are not sure
The variable SHALL stay unknown if the list has more than 32 elements, if the file does not tell the text of each element, if one is no url with `://`, or if code or configuration can change the list.

#### Scenario: Unknown element
- **WHEN** a loop runs over `List.of("http://a", load())` and calls `rest.delete(host + "/x")`
- **THEN** the only target is `{host}/x`

#### Scenario: List of another method
- **WHEN** a method loops over the inherited field `urls` and another method has a local variable `urls = List.of("http://a")`
- **THEN** the loop gives no known target

### Requirement: Java calls with a chosen HTTP method
The variable SHALL stay unknown in a file that chooses an HTTP method at run time.

#### Scenario: Two methods
- **WHEN** `HttpMethod m = f ? HttpMethod.PUT : HttpMethod.POST` and a loop over two urls calls `rest.exchange(host + "/x", m, null, X.class)`
- **THEN** PUT and POST `{host}/x` are reported, as without the known list

### Requirement: Java messages with an open exchange
The variable SHALL stay unknown in a file with a message whose exchange and routing key both have no single known text.

#### Scenario: Two exchanges
- **WHEN** `x` is `"a"` or `"b"` and a loop over two known urls runs `rabbit.convertAndSend(x, key, m)`
- **THEN** the messages to the exchanges `a` and `b` are reported, as without the known list

### Requirement: Java urls with the variable twice
The variable SHALL stay unknown if one concatenation or `format` call has it more than once.

#### Scenario: Format
- **WHEN** a loop over `http://a` and `http://b` calls `rest.delete(String.format("%s/x?from=%s", u, u))`
- **THEN** no target has the host of one element and the text of the other
