# Design

## Placement

- `java-extractor/src/extraction/loops/declared_values.rs`: the loops of a file with the elements of their lists. `passed_elements.rs` shares the search for loops and lambdas.
- `java-extractor/src/extraction/message_edges/rabbitmq/in_loops.rs`: one edge for each element, and which consumers keep their variable.
- `java-extractor/src/extraction/message_edges/rabbitmq/topology.rs`: which calls are edges.

## Causes

They are independent: (1) only bindings looked at the loops around them, (2) the element of `Arrays.asList(ARRAY)` was the name of the array. The false link of an exchange declared in a loop comes from (1). A third one, lists of other classes, is not part of this change.

## Decisions

- No second way to find values: the lists are those that bindings and HTTP calls already read.
- A consumer also keeps the name of its variable if the file does not bind all its queues, binds a queue with that name, or gives the variable to another method. A helper `bind(ch, q)` binds the queue by that name, and the equal text was the only link before.
- A change of a list counts for the variable that it names: the one in the nearest scope.
- The loops of a file are read once: a loop with 2000 calls was quadratic.
