## ADDED Requirements

### Requirement: RabbitMQ topology of Spring AMQP
In Java, `new DirectExchange(name)`, `FanoutExchange`, `TopicExchange`, `HeadersExchange` and the methods of `ExchangeBuilder` SHALL declare an exchange of that type, and `QueueBuilder.durable(name)` and `nonDurable(name)` a queue, as `new Queue(name)` does. `BindingBuilder.bind(queue).to(exchange)`, with the key of `with(key)` SHALL be a binding. The queue and the exchange SHALL have the name that they are made with in the binding, in a `@Bean` method of the same class that the binding calls without arguments, or in the `@Bean` method whose object a parameter of a `@Bean` method gets in its module: the only one of the type, `@Primary`, or the one that the qualifier or the name of the parameter names. If the queue or exchange is not sure, or its name is a variable of one of the methods or a constant of several classes, there SHALL be no binding. Test code SHALL declare none of these. The consumer SHALL be the service that listens to the queue, not the one that declares the binding, where a listener is known.

#### Scenario: Beans that call each other
- **WHEN** a method returns `BindingBuilder.bind(orders()).to(events()).with("order.*")` and `events()` returns `new TopicExchange("events")`
- **THEN** a message with the key `order.placed` to `events` reaches the listener of the queue that `orders()` makes

#### Scenario: Parameters
- **WHEN** a bean method with `@Qualifier("orders") Queue q, TopicExchange events` binds `q` to `events`
- **THEN** the binding has the queue of the bean `orders` and the only topic exchange, or the one called `events`

#### Scenario: Undecided parameter
- **WHEN** there are two queue beans and the parameter `Queue q` has neither a qualifier nor the name of one
- **THEN** there is no binding

#### Scenario: Key of a setting
- **WHEN** the key is a field with `@Value("${mq.key}")`
- **THEN** it has the value that the configuration of the service gives it, and without one the binding links nothing

#### Scenario: Binding for another service
- **WHEN** one service declares the binding and another one listens to the queue
- **THEN** in `agentic` the message goes to the one that listens
