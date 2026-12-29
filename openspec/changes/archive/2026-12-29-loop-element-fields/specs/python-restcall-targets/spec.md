## ADDED Requirements

### Requirement: Elements of Python loops
In a Python loop or comprehension over a list, set or tuple literal of dictionaries or tuples, or over `.items()` or `.values()` of a dictionary literal, inline or as the only value of a variable, a target of the loop or `s["key"]` of it SHALL have the text that each element has there. An element without a known text SHALL be unknown and SHALL NOT hide the others. There SHALL be no values if the loop can combine two values of one element, can leave out an element by a condition on it, if code can change the elements, or behind the loop.

#### Scenario: List of dictionaries
- **WHEN** a function runs `for s in services: requests.get(s["url"] + "/alive")` with `services = [{"url": "http://a"}, {"url": "http://b"}]` in the module
- **THEN** the targets are `http://a/alive` and `http://b/alive`

#### Scenario: Entries of a dictionary
- **WHEN** a function runs `for name, url in URLS.items(): requests.get(url + "/alive")` with a literal `URLS`
- **THEN** there is a target for each value of `URLS`

#### Scenario: Two values of one element
- **WHEN** a function runs `for s in services: requests.get(s["url"] + s["path"])`
- **THEN** the call has no known target

#### Scenario: Unknown element
- **WHEN** one of the dictionaries has `"url": load()`
- **THEN** the targets of the others stay

#### Scenario: Changed element
- **WHEN** the loop runs `s["url"] = load()` before the call
- **THEN** the call has no known target
