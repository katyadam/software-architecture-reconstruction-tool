# java-settings Specification

## Purpose
Give Java fields and parameters with `@Value` the value of their Spring setting, so that URLs and message destinations made of them are known.

## Requirements

### Requirement: Annotated fields and parameters have the value of their setting
A Java field, or a parameter of a method or constructor, with `@Value` and a text with placeholders SHALL have that text with the values of the module of its file, if its type is a string or an integer. A value of the module SHALL win over the default in the placeholder. A field that is assigned once, in a constructor or method, from such parameters and literals SHALL have the concatenated value. A field that is assigned otherwise SHALL have no known value in expressions.

#### Scenario: Concatenated URL
- **WHEN** `application.yml` has `beta.url: http://beta:8080` and a class with `@Value("${beta.url}") String base` requests `base + "/items"`
- **THEN** the call has the target `http://beta:8080/items`

#### Scenario: Host and port from a constructor
- **WHEN** a constructor with `@Value("${h:beta}") String h, @Value("${p:80}") int p` sets `this.base = "http://" + h + ":" + p`
- **THEN** a request to `base + "/items"` has the target `http://beta:80/items`

#### Scenario: Topic from a part
- **WHEN** a class sends to `topic + ".x"` and the setting of `topic` is `orders`
- **THEN** the edge has the known topic `orders.x`

### Requirement: A setting without a value stays unresolved
A setting without a value and default SHALL have no known value, and neither SHALL a Spring expression `#{..}`. A value that names a loopback host, or a public host with a scheme, port or path, SHALL count as unknown in expressions, so that a call is still found by its path. A bare dotted value SHALL be known: it can be a topic.

#### Scenario: Missing key
- **WHEN** a class sends to a field with `@Value("${app.topic}")`, no file of its module sets `app.topic`, and another service consumes from the topic `app.topic`
- **THEN** the services are not linked

#### Scenario: Local default
- **WHEN** a request goes to `base + "/items"` with `@Value("${beta.url:http://localhost:8081}") String base`
- **THEN** the target is `{base}/items`

### Requirement: Libraries get the values of their services
A module without an application configuration SHALL get, for each key that it does not define, the value that all services depending on it have. If they do not all have the same one, the key SHALL have no value in that module, and a default SHALL NOT count.

#### Scenario: Different values
- **WHEN** two services use a class of a library that sends to a setting, and each sets another topic
- **THEN** the topic is unresolved for both

#### Scenario: Same value
- **WHEN** both services set the topic to `orders`
- **THEN** the topic is `orders`

#### Scenario: Dotted topic
- **WHEN** the setting of `topic` is `shop.orders.eu` and a class calls its method `emit(topic)`, which sends to its parameter
- **THEN** the edge has the known topic `shop.orders.eu`

### Requirement: Secrets are no values
A placeholder whose key names a secret SHALL have no value, neither from a file nor as a default, wherever placeholders are resolved. A secret word is, in any case and with any separators, `password`, `passwd`, `pwd`, `secret`, `token`, `credential`, `passphrase`, or `api`, `access`, `private`, `encryption` or `signing` followed by `key`, or `pass` as a whole word. A key that ends in a secret word SHALL name a secret, unless the part after the last dot has more words and only an earlier part has a channel word. Any other key with a secret word SHALL name a secret, unless it has a channel word or an address word. Channel words are topic, queue, exchange, routing, binding, destination and channel; address words are url, uri, host, hostname, port, path, address and endpoint. They SHALL be compared as whole words, split at separators and camel case. The user information of a URL, and the value of each query parameter that names a secret, SHALL be removed from a text with resolved placeholders. Literals in the source code, and secrets in the path of a URL like `slack.webhook.url`, are not covered.

#### Scenario: Key in a query
- **WHEN** `api.key` is set and a class requests `base + "/items?api_key=" + key` with `@Value("${api.key}") String key`
- **THEN** the call still has the host and path, and no output contains the value of `api.key`

#### Scenario: Password in a URL
- **WHEN** `base` is `http://user:pw@beta:8080`
- **THEN** a request to `base + "/items"` has the target `http://beta:8080/items`

#### Scenario: Routing key
- **WHEN** a message goes to `${routing.key}` and `routing.key` is `orders`
- **THEN** the edge has the known routing key `orders`

#### Scenario: Channel with a name like a secret
- **WHEN** a class sends to a setting with the key `kafka.topic.password-reset` and the value `password-resets`
- **THEN** the edge has the known topic `password-resets`

#### Scenario: Password of a host
- **WHEN** a setting has the key `rabbitmq.host.password`
- **THEN** it has no value
