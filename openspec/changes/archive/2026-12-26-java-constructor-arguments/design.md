# Design

## Decisions

- **One mechanism.** Java implements `FindObjects` of `statix`, like Python. `extractor-runtime` only turns it on, and asks the language for the receiver of a call, since a Java call text contains its arguments.
- **One index.** The `new` expressions, subclasses and assigned names of all files are read once per run.
- **Sure values only.** A field counts if one known text reaches the end of the constructor. Fields are kept per declaring class, so that a hidden private one is no other.
- **Depth.** Three makers are followed. More are rare, and each multiplies the contexts.
- **Unknown objects.** They stay beside the known ones of another module, so that a service with an unknown object is not given the certain value of another.

## Placement

| Piece | File |
|---|---|
| Finder, what a method sees | `java-extractor/src/extraction/objects/mod.rs` (new) |
| Index of `new` expressions and classes | `java-extractor/src/extraction/objects/index.rs` (new) |
| Values of arguments | `java-extractor/src/extraction/objects/arguments.rs` (new) |
| What constructors do | `java-extractor/src/extraction/objects/constructors.rs` (new) |
| Objects with a name | `java-extractor/src/extraction/objects/named.rs` (new) |
| Constructors of Lombok and records | `java-extractor/src/extraction/generated_constructors.rs` (new) |
| Fields that can be set again | `java-extractor/src/extraction/fields.rs`, `models/src/ir/syntax.rs` |
| Receiver of a call | `models/src/ir/language_rules.rs`, `java-extractor/src/language_rules.rs` |
| Fields in helper methods | `statix/src/symbolic/calls.rs` |
| Use of the finder | `extractor-runtime/src/pipeline/pass3/language_backend.rs` |
