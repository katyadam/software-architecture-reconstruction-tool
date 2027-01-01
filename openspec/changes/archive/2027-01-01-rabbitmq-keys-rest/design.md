# Design

## Placement

See the proposal.

## Decisions

- `assigned` already finds the only value of a variable for loops over lists, in the right function, and gives none if code can change it. Tables use it for the variable and for the dictionary. No second look-up of names.
- The parser writes the call of each entry, `$entry(placed(m), low(m))`. The binder and the evaluator then treat these like any other call of a helper.
- `$if` keeps an unknown value beside the known ones, and then a field stays unresolved. Of a table each entry counts alone, so `$entry` leaves unknown values out.
- A destination is read by its text, without the tree around it. So a call in an argument, `basic_publish(x, handler(m), b)`, is bound by its text before the statement, as the parts of loop elements are.
- A call of a table in the arguments of another one is unknown: it would be there once for each entry, at each level.
- Tables in other files need the look-up of imports, which the parser does not have. A first version did this by names, with 196 lines, and mixed methods, classes and modules of one name.
