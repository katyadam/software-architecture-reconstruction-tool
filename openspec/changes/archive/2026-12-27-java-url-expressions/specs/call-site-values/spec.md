## ADDED Requirements

### Requirement: Values of a Java switch
A Java `switch` that is used as a value in a URL or message destination SHALL have the values of its cases, written as `case 1 -> a;`, with `yield` in a block or with `yield` after `case 1:`. A case that throws SHALL add no value.

#### Scenario: URL from a switch
- **WHEN** a method calls `switch (n) { case 1 -> "http://beta/i"; default -> throw new E(); }`
- **THEN** the call targets `http://beta/i`

### Requirement: Variables around an anonymous class
A call in a method of a Java anonymous class SHALL see the variables of the method around the class. A name that the anonymous class, its methods or its supertypes declare SHALL NOT take the value of the outer variable.

#### Scenario: Outer URL
- **WHEN** a method declares `String url = "http://beta/i"` and a `Runnable` in it calls `url`
- **THEN** the call targets `http://beta/i`

#### Scenario: Own field hides the outer variable
- **WHEN** the anonymous class declares its own field `url` with an unknown value
- **THEN** the call has no known target

### Requirement: Java expressions that give a URL
`URI.create(x)`, `new URI(x)`, `new URL(x)` and `y = x` in a Java URL SHALL have the value of `x`, `a.concat(b)` that of `a + b` if `a` is a text or a call, and a `UriComponentsBuilder` chain that of its first URL and its paths that start with a slash, also if a part calls a helper method. A part of such a URL, or one that another method changed, SHALL be unknown.

#### Scenario: Address of a helper
- **WHEN** a method calls `URI.create(find(n))` and `find` returns `http://beta/i`
- **THEN** the call targets `http://beta/i`

#### Scenario: Builder with another host
- **WHEN** a method calls `UriComponentsBuilder.fromHttpUrl("http://decoy/i").host(h).toUriString()`
- **THEN** the call does not target `decoy`

### Requirement: Java topic helpers
A Java message destination from a helper method SHALL have the text that the helper returns, also if the method is statically imported. `return null` SHALL NOT discard the text of the other returns, and a return with an unknown value SHALL.

#### Scenario: Helper that can return null
- **WHEN** a helper runs `if (n > 0) { return "orders"; } return null;` and a method sends to it
- **THEN** there is a producer edge for `orders`
