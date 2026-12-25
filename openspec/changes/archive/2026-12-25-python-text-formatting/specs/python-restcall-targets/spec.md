## ADDED Requirements

### Requirement: Texts built by methods
In Python `format`, `replace`, `strip`, `lstrip`, `rstrip` and `join` called on a known text, and `%` with a known text on the left, SHALL give the text that the program gets, also in the argument of a call, at module level and in a variable with a topic. A value that is not known SHALL be a hole in its place. So SHALL a field without an argument or with a format that changes the value. An object that is not known to be a text SHALL NOT be treated as one, and `%` on numbers SHALL give no text.

#### Scenario: Known host
- **WHEN** `HOST` is `http://beta` and a function calls `requests.get("{}/items".format(HOST))` or `requests.get("%s/items" % HOST)`
- **THEN** the target is `http://beta/items`

#### Scenario: Format text in a constant
- **WHEN** `URL` is `http://{host}/items` and a function calls `requests.get(URL.format(host="beta"))`
- **THEN** the target is `http://beta/items`

#### Scenario: Unknown value
- **WHEN** a function calls `requests.get("{}/items/{}".format(HOST, item))` and `item` is a parameter
- **THEN** the target is `http://beta/items/{item}`, as with an f-string

#### Scenario: Cache key
- **WHEN** a function calls `cache.get("items:{}".format(item))`
- **THEN** no REST call is reported

#### Scenario: Own class with such a method
- **WHEN** a class of the project has a method `format` and a function calls `"{}/items".format(HOST)`
- **THEN** the method of the text counts

#### Scenario: Date
- **WHEN** a function calls `date.today().replace(day=1)`
- **THEN** its value is unknown
