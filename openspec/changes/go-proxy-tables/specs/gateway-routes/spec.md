## ADDED Requirements

### Requirement: Go reverse proxies made from a table
A reverse proxy whose target comes from the variables of a `range` loop SHALL give one route fact for each entry of the table with a known target. The path pattern SHALL be read with the same entry. The table SHALL be a map, slice or array literal, in place, in a variable of the package or an imported one, or an argument of the function with the loop. The entries SHALL be values or structs, with or without field names. An entry without a known target SHALL give nothing and SHALL NOT change the others. The table SHALL be unknown if the file sets items of it, if the loop variable gets another value, or if a condition in the loop compares an entry with something else than an empty value. A target read by a helper with the name of a variable and a default SHALL have the value of the variable, else the default.

#### Scenario: Map of prefixes
- **WHEN** a gateway loops over `map[string]string{"user": "http://user:8080", "cart": "http://cart:8080"}` and registers `"/"+prefix+"/"` with a proxy to `base`
- **THEN** the route facts are `/user/` with target `http://user:8080` and `/cart/` with target `http://cart:8080`, and no other

#### Scenario: Entry without a target
- **WHEN** one value of the table is `lookup()`
- **THEN** only the other entries give route facts

#### Scenario: Entries told apart
- **WHEN** the loop has `if prefix == "admin" { continue }`
- **THEN** no route fact

#### Scenario: No proxy
- **WHEN** a loop over a map of hosts makes no proxy
- **THEN** no route fact
