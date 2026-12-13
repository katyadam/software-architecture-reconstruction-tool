## ADDED Requirements

### Requirement: Placeholders in message edges resolve through the module classpath
After Pass 3, every `${key}` and `${key:default}` in a message edge's destination, topic, queue, exchange and routing key SHALL be replaced by the value of `key` in the scope of the deepest module containing the edge's file. A module's scope SHALL hold its own resource properties, overriding, recursively, those of the project modules it depends on. A missing key SHALL give its default, else the bare key. The step SHALL not depend on protocol or language; languages only contribute scopes.

#### Scenario: Shared module value
- **WHEN** `order/pom.xml` depends on artifact `common`, `common/src/main/resources/shared.properties` holds `topic.name.order=t_order`, and an edge in `order/` has topic `${topic.name.order}`
- **THEN** the edge's topic and destination are `t_order`

#### Scenario: Own value wins
- **WHEN** a module and the module it depends on both define `k`
- **THEN** a placeholder `${k}` in the first module resolves to the first module's value

#### Scenario: Default used
- **WHEN** an edge's topic is `${missing:fallback}` and no scope defines `missing`
- **THEN** the topic is `fallback`

#### Scenario: Unresolved keeps the key
- **WHEN** an edge's topic is `${missing}` and no scope defines `missing`
- **THEN** the topic is `missing`, as before this change

#### Scenario: YAML properties
- **WHEN** a module's `application.yml` holds `topic:` / `name:` / `order: t_order`
- **THEN** `${topic.name.order}` resolves to `t_order` in that module

### Requirement: Java placeholder sources
The Java adapter SHALL treat a directory with `pom.xml` or `build.gradle(.kts)` as a module, its `src/main/resources` `.properties`, `.yml` and `.yaml` files as its resources, and a Maven dependency on another module's artifactId or a Gradle `project(':x')` as a dependency. A Kafka topic held by a `@Value("${key}")` field or parameter SHALL stay `${key}` until the resolution step, read by a shared `@Value` helper.

#### Scenario: Constructor @Value topic
- **WHEN** `kafkaTemplate.send(orderTopic, key, payload)` sends to a constructor parameter `@Value("${topic.name.order}") String orderTopic`
- **THEN** the producer edge leaves extraction with topic `${topic.name.order}` and is resolved by the scopes
