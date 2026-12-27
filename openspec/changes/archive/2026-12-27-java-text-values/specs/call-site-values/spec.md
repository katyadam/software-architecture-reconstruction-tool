## ADDED Requirements

### Requirement: Texts of Java builders
A local Java `StringBuilder` or `StringBuffer` that the code only appends to and reads SHALL have the text of its constructor and its `append` calls up to the call, in URLs and message destinations. The text of a builder that anything else can change, such as `insert`, `replace`, an alias, a method it is passed to or an inner class, and of a builder in a field SHALL be unknown.

#### Scenario: Appended URL
- **WHEN** a method runs `sb = new StringBuilder("http://beta"); sb.append("/items"); call(sb.toString())`
- **THEN** the call targets `http://beta/items`

#### Scenario: Builder that a method can change
- **WHEN** a method runs `sb = new StringBuilder("http://decoy/items"); fix(sb); call(sb.toString())`
- **THEN** the call has no known target

### Requirement: Choices and String methods in Java
`a ? b : c` in a Java URL or message destination SHALL have the values of `b` and of `c`, with a link for each, and an unknown side SHALL NOT discard the other, except in a local variable that is a message destination. `String.valueOf(x)`, `x.trim()`, `x.strip()` and `x.intern()` SHALL have the value of `x`, and so SHALL `x.toString()` if `x` is a text.

#### Scenario: Topic of a choice
- **WHEN** a method sends to `f ? "orders" : "refunds"`
- **THEN** there is one producer edge for `orders` and one for `refunds`

### Requirement: Methods that every Java object has
A call of `toString`, `hashCode`, `equals` or `clone` on another object SHALL run the method of a project class only if the receiver is known to have that type.

#### Scenario: toString of a library type
- **WHEN** a URL ends with `id.toString()`, `id` is a `UUID` and a project class declares `toString()`
- **THEN** the URL has a hole for the id and not with the text of the project class
