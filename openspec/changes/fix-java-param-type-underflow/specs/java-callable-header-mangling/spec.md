# Spec Delta

## Purpose

Defines how a Java method header is turned into a mangled name (`name(Type1,Type2)`) used to key callables, including robustness against degenerate parameters.

## ADDED Requirements

### Requirement: Parameters without type tokens do not abort mangling
Mangling SHALL NOT panic when a parameter piece is empty or contains only annotations and/or `final`, or a single remaining token. Such a piece SHALL contribute an empty type.

#### Scenario: Annotation-only piece from a comma inside an annotation string
- **WHEN** the header is `PlatformEventGeneratorHook( @Nonnull @Value("#{'${x}'.split(',')}") List<String> xs, @Value("${y:false}") final boolean y)`
- **THEN** mangling completes and the mangled name ends with `,boolean)`

#### Scenario: Empty, annotation-only and final-only parameters
- **WHEN** the parameter is `""`, `@Nonnull`, `final` or `@Nonnull final name`
- **THEN** its type is the empty string

#### Scenario: Regular parameter
- **WHEN** the parameter is `@Nonnull final List<String> names`
- **THEN** its type is `List<String>`

### Requirement: Reversed brackets do not abort generic unwrapping
Unwrapping a generic datatype SHALL NOT panic when the last closing bracket precedes the first opening bracket; the datatype SHALL be returned unchanged.

#### Scenario: Garbled datatype from docstring text
- **WHEN** the datatype is `a>b<c` with brackets `<`/`>`
- **THEN** the result is `a>b<c`

### Requirement: Lone quote parts do not abort Java URI resolution
Java URI resolution SHALL NOT panic when a `+`-separated part of a target template is a single `"`; the part SHALL be kept verbatim.

#### Scenario: Literal containing a plus sign
- **WHEN** the target template is `"a+" + x`
- **THEN** URI resolution returns exactly one URI

### Requirement: Cyclic Python assignment chains do not hang type inference
Python argument type inference SHALL terminate when following assignments revisits a variable name; when no declared type is found on the way, the type SHALL stay unresolved.

#### Scenario: Self-assignment
- **WHEN** the only assignment for `x` is `x = x` with no type
- **THEN** type resolution for `x` returns no type

#### Scenario: Two-variable cycle
- **WHEN** the assignments are `a = b` and `b = a`, both untyped
- **THEN** type resolution for `a` returns no type
