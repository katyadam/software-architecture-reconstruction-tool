# message-destinations Specification

## Purpose
Defines how the exchange, routing key, queue and topic of a message edge are resolved from source values, so that string literals are never mistaken for names.

## Requirements

### Requirement: String literals are not looked up
The extractor SHALL use the content of a string literal as the exchange, routing key, queue or topic of a message edge without resolving it as a variable, field or constant. This SHALL hold for Go, Java and Python, and in Go also when the literal reaches the call through a variable, constant, struct field, constructor field or function argument. In Python it SHALL hold for the fallback of a conditional expression, for parentheses and for an f-string without holes. In Go it SHALL hold for a literal in a call that returns its only argument: a project function that does nothing else, a known library function such as `aws.String`, `string(..)`, and `fmt.Sprintf` with only literals. A literal inside any other call expression SHALL stay a name to resolve, because it may name a setting.

#### Scenario: Go local with the same first word
- **WHEN** a Go function has a local, parameter or file global `payment` and calls `ch.Publish("payment.exchange", "payment.processed", ...)`
- **THEN** the edge has exchange `payment.exchange` and routing key `payment.processed`

#### Scenario: Go literal passed through a wrapper
- **WHEN** a function with a local `payment` passes `"payment.exchange"` to a wrapper that publishes to its parameter
- **THEN** the edge has exchange `payment.exchange`

#### Scenario: Constant with a matching suffix
- **WHEN** a Java or Python file defines `ORDER_EXCHANGE = "orders"` and publishes to the literal `"payment.exchange"`
- **THEN** the edge has exchange `payment.exchange`

#### Scenario: Setting name in a call
- **WHEN** a Go file publishes to `os.Getenv("ORDERS_TOPIC")` and `ORDERS_TOPIC` is configured as `orders.v1`
- **THEN** the edge has topic `orders.v1`

#### Scenario: Go pointer helper
- **WHEN** a Kafka message has `Topic: strPtr("payment.processed")`, the project declares `func strPtr(s string) *string { return &s }`, and the function has a local `payment`
- **THEN** the edge has the known topic `payment.processed`

#### Scenario: Python conditional
- **WHEN** a file with `payments = "other"` publishes to `None if flag else "payments"` or to `"payments" if flag else "payments"`
- **THEN** the edge has the known routing key `payments`

### Requirement: Names are still resolved
The extractor SHALL resolve a destination given as a name or selector to its statically known value.

#### Scenario: Constant as exchange
- **WHEN** a file defines `EXCHANGE = "payment.exchange"` and publishes to `EXCHANGE`
- **THEN** the edge has exchange `payment.exchange`

#### Scenario: Go struct argument
- **WHEN** a Go wrapper publishes to `cfg.Exchange` and its caller passes `Config{Exchange: "payment.exchange"}`
- **THEN** the edge has exchange `payment.exchange`

### Requirement: Unresolved destinations are marked
A message edge SHALL list in `unresolved` each of topic, queue, exchange and routing key whose value is not known, with the project declaration the text reads if there is one. A field with a literal, a deployed value, a default the tool uses, or a value from the user's constants SHALL NOT be listed. Whether a constant's value is known SHALL depend on the declaration that the name reads in its file, not on other declarations of that name. A value taken from a constant whose name is only similar SHALL be listed with `guess: true`. An edge file without `unresolved` SHALL load with an empty list.

#### Scenario: Variable without a value
- **WHEN** a service publishes to `os.environ.get('TOPIC')` and nothing sets `TOPIC`
- **THEN** the edge lists `topic` as unresolved

#### Scenario: Spring placeholder
- **WHEN** a destination is `${topic.name}` and no property file defines `topic.name`
- **THEN** the edge lists the field as unresolved

#### Scenario: Similar name
- **WHEN** a class subscribes to `self.topic`, its own parameter, and the only matching constant is `CONTROL_TOPIC = "control"`
- **THEN** the edge has topic `control` and lists `topic` with `guess: true`

#### Scenario: Same name in another file
- **WHEN** a file defines or imports `TOPIC = "orders"` and publishes to `TOPIC`, and another file has `TOPIC = orders` without a value for `orders`
- **THEN** the edge has the known topic `orders`

### Requirement: Equal text is no proof
Two destinations SHALL agree when both values are known or guessed and equal, or when both are unresolved and read the same project declaration, also if they name it differently. `cli` with `--scrape` SHALL NOT link destinations that share only unresolved text. `cli` without it SHALL keep such a link and set `unresolved: true` on its message. For an exchange, both exchange and routing key SHALL agree.

#### Scenario: Same variable in two services
- **WHEN** `alpha` publishes to and `beta` consumes from `os.environ.get('TOPIC')`, without a value for either
- **THEN** `cli` links them with `unresolved: true`, and `cli --scrape` does not link them

#### Scenario: Shared module
- **WHEN** both services import `TOPIC` from one shared module and its value is unknown
- **THEN** they are linked and the message is not unresolved

#### Scenario: Only the exchange is known
- **WHEN** producer and binding use exchange `"dlx"` and routing key `os.Getenv("KEY")`, without a value for `KEY`
- **THEN** the link is unresolved

### Requirement: Go queue variables have the declared name
The Go extractor SHALL resolve `q.Name` to the name in the last `QueueDeclare` or `QueueDeclarePassive` before it that `q` is assigned from, also as an argument of a wrapper. If that name is empty, the queue SHALL be the empty name, and equal empty names SHALL NOT prove that two queues are the same.

#### Scenario: Declared queue
- **WHEN** a function runs `q, err := ch.QueueDeclare("q1", ..)`, `ch.QueueBind(q.Name, "a", "shop", ..)` and `ch.Consume(q.Name, ..)`
- **THEN** binding and consumer have the known queue `q1`

#### Scenario: Name from the server
- **WHEN** two services each declare a queue `""` and bind it with different keys
- **THEN** `cli --scrape` and `agentic` link a producer only to the service whose key matches

### Requirement: Go exchange declarations carry the type
The Go extractor SHALL give a message edge of role `ExchangeDeclaration` for each `ExchangeDeclare` or `ExchangeDeclarePassive` whose type is a known `direct`, `fanout`, `topic` or `headers`, or the library's constant for it. Any other type SHALL give no edge.

#### Scenario: Library constant
- **WHEN** a file runs `ch.ExchangeDeclare("shop", amqp.ExchangeFanout, ..)`
- **THEN** there is an exchange declaration of `shop` with type fanout

### Requirement: Fields of one list item stay together
When exchange, routing key or queue of a Go message edge are fields of the variable of a loop over a list, each edge SHALL hold the values of one item.

#### Scenario: List of bindings
- **WHEN** a loop over `{Queue: "q1", Key: "a"}, {Queue: "q2", Key: "b"}` binds `b.Queue` with `b.Key`
- **THEN** there are two bindings, `q1` with `a` and `q2` with `b`

### Requirement: Python queue and exchange variables have the declared name
In Python a variable, module variable or attribute of `self` that is assigned from `queue_declare` (pika), or from `declare_queue`, `get_queue`, `declare_exchange` or `get_exchange` (aio_pika), SHALL stand for the declared name in every later RabbitMQ call, also as `result.method.queue` and `queue.name`. The last assignment before the call SHALL count; assignments in other functions SHALL count only if they agree. A queue declared without a name SHALL have the empty name, and SHALL NOT link two services.

#### Scenario: Server-named queue
- **WHEN** a service assigns `result = channel.queue_declare(queue='', exclusive=True)`, binds `result.method.queue` to exchange `shop` with key `a` and consumes it
- **THEN** a service that publishes to `shop` with key `a` is linked to it, and one that consumes another server-named queue is not

#### Scenario: Variable used again
- **WHEN** a variable holds queue `b1`, is bound with key `a`, then holds queue `b2` and is bound with key `b`
- **THEN** the bindings are `b1` with `a` and `b2` with `b`

### Requirement: Python bindings and exchange declarations are edges
The Python extractor SHALL give a message edge of role `Binding` for `queue_bind` of pika and `bind` of an aio_pika queue, with the queue name as routing key if there is none. It SHALL give one of role `ExchangeDeclaration` for `exchange_declare` and `declare_exchange` with a literal type or a member of `ExchangeType`; without a type the exchange is direct, unless the call is passive. Any other type SHALL give no edge.

#### Scenario: Pairs of a wrapper
- **WHEN** two callers pass `shop`, `a` and `pay`, `b` to a static method that binds its exchange and routing key
- **THEN** the bindings are `shop` with `a` and `pay` with `b`, and no other pair

### Requirement: aio_pika calls need a known object
`publish`, `bind`, `consume`, `iterator` and `get` SHALL give a message edge only in a file that imports aio_pika, and only on an object that is known to be a queue or an exchange of it, or on `default_exchange`.

#### Scenario: Method of another library
- **WHEN** a file imports aio_pika and calls `redis.publish("shop", "a")`
- **THEN** there is no message edge

### Requirement: Settings in parameters
A field of a parameter whose annotated class derives from `BaseSettings`, also in `Annotated` or `Optional`, SHALL have the declared value of the class, also when a caller passes it to a wrapper. It SHALL NOT if a function of the file binds the name to something else, or for other classes, because a caller gives their values.

#### Scenario: Injected settings
- **WHEN** a handler with `settings: Annotated[Settings, Depends(get_settings)]` calls a wrapper with `exchanger=settings.exchanger`
- **THEN** the message goes to the default of the field `exchanger`

### Requirement: Kafka topics from the callers of a Go function
When a Go function uses a Kafka client with a topic that is its parameter, or a field that a constructor sets from a parameter, the extractor SHALL give one message edge per caller with the topic of that caller. The edge SHALL belong to the caller's file, also when the function lies in a shared package. Whether a call uses a Kafka client SHALL depend on the imported library, and whether a call runs the function SHALL depend on the import path or the declared type of the receiver. A topic that no caller tells SHALL give no edge.

#### Scenario: Shared producer
- **WHEN** `alpha` calls `events.Send(p, "orders")`, `gamma` calls `events.Send(p, "payments")`, and `Send` in a shared package sends `&sarama.ProducerMessage{Topic: topic}` into `p.Input()`
- **THEN** `alpha` produces only `orders` and `gamma` only `payments`

#### Scenario: Setting of the caller
- **WHEN** the caller passes `os.Getenv("ORDER_TOPIC")` and its service sets `ORDER_TOPIC=orders`
- **THEN** `agentic` links it to the consumer of `orders`

#### Scenario: Same name in another package
- **WHEN** `alpha/events.Send` publishes with NATS, `gamma/events.Send` with Kafka, and `alpha` calls its own
- **THEN** `alpha` has no Kafka edge

#### Scenario: Unknown topic
- **WHEN** the only caller passes a variable without a known value
- **THEN** there is no message edge

### Requirement: Topics of a Go client configuration
Topics of a kafka-go reader or writer configuration SHALL come only from `Topic` or `GroupTopics`. A `kafka.Writer` literal with `Topic` SHALL give a producer edge.

#### Scenario: Only brokers
- **WHEN** one service makes a writer and another a reader with `Brokers: []string{"k:9092"}` and no common topic
- **THEN** they are not linked

### Requirement: Python destinations that are expressions
In Python a topic, queue, exchange or routing key that is an expression SHALL have the values that the expression gives at the call: environment lookups, `or`, conditionals, f-strings, `+`, `%`, `format`, `join`, `replace`, adjacent literals and calls of project functions. Each value SHALL give an edge. If a part of it is unknown, the destination SHALL be unresolved, and no name or literal in the expression SHALL be its text. The last value of an `or` or of a conditional SHALL count alone if the others are unknown. This SHALL hold for arguments that a caller passes to a wrapper, and for a module constant that is declared as an expression once, also in the module that imports it.

#### Scenario: Default of a lookup
- **WHEN** a function calls `producer.send(os.environ.get("T", "orders"), v)` and nothing sets `T`
- **THEN** the message goes to `orders`

#### Scenario: Fallback
- **WHEN** `go(v, topic=None)` calls `producer.send(topic or "orders", v)`
- **THEN** the message goes to `orders`

#### Scenario: Conditional constant
- **WHEN** a module has `TOPIC = "a" if os.environ.get("X") else "b"` and consumes `TOPIC`
- **THEN** there are consumers of `a` and of `b`

#### Scenario: Unknown part
- **WHEN** a file has `PAYMENTS = "payments"` and a function sends to `x + ".payments"` with an unknown `x`
- **THEN** the topic is unresolved and links no consumer of `payments`

### Requirement: Python variables hide module constants
In Python a variable that the function, or a function around it, binds SHALL hide the module constant with its name, also if its value is unknown. A name that the function declares `global` SHALL be that of the module.

#### Scenario: Variable of the outer function
- **WHEN** a module has `X = "a"`, and `go` sets `X = "orders"` and defines `f`, which sends to `X`
- **THEN** the message goes to `orders`

#### Scenario: Unknown value
- **WHEN** a module has `X = "a"`, and a function sets `X = read()` and sends to `X`
- **THEN** the topic is unresolved and links no consumer of `a`

### Requirement: Python loop variables
In a Python function, the variable of a loop or comprehension over a list, set or tuple of string literals SHALL have each of them as value, also if the list is the only value of a variable of the function or module and no code changes it or uses its elements. The same SHALL hold for the values that a loop reads of the elements of a literal, see "Elements of Python loops". A variable of another loop SHALL be unknown, and its name SHALL NOT be a destination.

#### Scenario: List of topics
- **WHEN** a function runs `for t in ["orders", "payments"]: producer.send(t, v)`
- **THEN** there are messages to `orders` and `payments`, and none to `t`

#### Scenario: Topics of a dictionary
- **WHEN** a function runs `for n, t in {"o": "orders", "p": "payments"}.items(): producer.send(t, v)`
- **THEN** there are messages to `orders` and `payments`

#### Scenario: Unknown list
- **WHEN** a function runs `for t in topics: producer.send(t, v)` with an unknown `topics`
- **THEN** the topic is unresolved and links no consumer of `t`

### Requirement: Unknown Python variables are no destination
In Python the name of a variable that a function, or one around it, binds SHALL NOT be a destination if its value is unknown, also if a constant of the module or a topic has that name. A constant whose name differs only in case, or ends in `_` and that name, still gives the value.

#### Scenario: Topic with the name of a parameter
- **WHEN** `def emit(v, t): producer.send(t, v)` has no known caller and a service consumes the topic `t`
- **THEN** there is no edge between them

#### Scenario: Constant with the name in upper case
- **WHEN** `def emit(v, orders_topic): producer.send(orders_topic, v)` has no known caller and there is a constant `ORDERS_TOPIC = "orders"`
- **THEN** the topic is `orders`

#### Scenario: Last side of an and
- **WHEN** a function sends to `flag and "orders"`
- **THEN** the topic is `orders`

### Requirement: Python objects of other libraries reach no Kafka topic
A Python call with the name of a Kafka method SHALL NOT be a Kafka message edge if every value that its object can have comes from a library that is neither part of the project nor for Kafka. If the origin of one value is unknown, the edge SHALL stay.

#### Scenario: Socket
- **WHEN** a function sends with `sock.send("orders", v)`, `sock = socket.socket()`, and a service consumes the topic `orders`
- **THEN** there is no edge between them

#### Scenario: Context manager
- **WHEN** `async with websockets.connect(url) as ws:` contains `ws.send("orders")`
- **THEN** there is no Kafka message edge

#### Scenario: Unknown object
- **WHEN** a function sends with `self.producer.send("orders", v)` and a base class sets `self.producer`
- **THEN** the message edge for `orders` stays

#### Scenario: What a library hands out
- **WHEN** a function sends with `p.send("orders", v)` and `p = LocalProxy(make)`, `make` being a function of the project
- **THEN** the message edge for `orders` stays

#### Scenario: Several values
- **WHEN** one branch sets `p = socket.socket()` and another `p = KafkaProducer()` before `p.send("orders", v)`
- **THEN** the message edge for `orders` stays

### Requirement: Callers of a Go function by package
A call SHALL count for a Go function that sends or receives messages only if the calling file lies in the function's package or imports that package. An import SHALL be resolved through `go.mod`. If no `go.mod` explains it, for example because the module is missing from the copy, the import SHALL name the package whose last two directory parts end the import path. If several packages do, the import SHALL name the one that shares the most parts with the end of the import path; of equal ones, not one that has another import path by its own `go.mod`, and then the one nearest to the importing file, because a service imports its own packages and copies more often than those of its neighbours; and none if that leaves more than one. The importing file's own package SHALL NOT be a candidate. A method that no such call reaches SHALL keep the rule for names that the project declares once.

#### Scenario: Same inner folders in two services
- **WHEN** `alpha` and `gamma` each have a package `src/bus` with a function `Send`, and each calls its own
- **THEN** `alpha` sends only what `alpha/src/bus` sends, and `gamma` only what `gamma/src/bus` sends, with one `go.mod`, with one per service, and without any

#### Scenario: Shared package
- **WHEN** `alpha` and `gamma` both import `shared/src/bus` and call `Send`
- **THEN** both send the message

#### Scenario: Module missing from the copy
- **WHEN** both import `x.y/shared/src/bus`, no `go.mod` declares `x.y/shared`, and `common/src/bus` is the only package with this end
- **THEN** both count as callers of `common/src/bus`

#### Scenario: Look-alike of a missing module
- **WHEN** in addition `alpha` and `gamma` have a `go.mod` and a package `src/bus` of their own
- **THEN** `alpha` and `gamma` still count as callers of `common/src/bus` for that import

#### Scenario: Copies of one module
- **WHEN** `alpha` and `gamma` each hold a copy of the module `x.y/shared`, as a module or in `vendor`, and import `x.y/shared/src/bus`
- **THEN** each is a caller of its own copy only

#### Scenario: Nothing tells the packages apart
- **WHEN** no `go.mod` explains the import `x.y/delta/src/bus`, and only `beta/src/bus` and `gamma/src/bus` exist, neither nearer to the importing file
- **THEN** the file is a caller of neither

### Requirement: Java event objects are sent only with evidence
Creating an object SHALL NOT be a RabbitMQ producer by itself, whatever its class is called. It SHALL be a producer for the queue named after its class if a function outside of tests sends an object of that class or of a supertype with a RabbitMQ client, and some module imports, directly or through others, from both the module of that function and that of the creating code. A module counts as importing from itself. Imports in tests SHALL NOT count. Only the values that the message argument is made of SHALL count as sent; for a parameter of type `Object` or `String` these are the values that callers pass. The producer SHALL belong to the file that creates the object. The rule SHALL apply only if the project has a handler of a class (`MessageHandler<E>`) or if the sending function reads the class of an object.

#### Scenario: No messaging code
- **WHEN** a service only returns `new OrderCreated(1L)` and another one listens to a queue `OrderCreated`
- **THEN** there is no edge

#### Scenario: Shared outbox
- **WHEN** a shared package sends `data instanceof IntegrationEvent event` with a `RabbitTemplate`, service A creates a `PriceChange`, which is an `IntegrationEvent`, and B implements `MessageHandler<PriceChange>`
- **THEN** A links to B, and the shared package is no producer

#### Scenario: Another client
- **WHEN** the shared package sends the event with a `KafkaTemplate` only
- **THEN** there is no RabbitMQ edge

#### Scenario: A service that reads one event and sends another
- **WHEN** a method takes an `OrderCreated` and sends a `new StockReserved(..)`
- **THEN** only `StockReserved` is sent

#### Scenario: A reader that creates the event
- **WHEN** A sends a shared event class with its own code, and C, which has no sending code, creates an object of it
- **THEN** C is no producer

#### Scenario: Only test code creates the event
- **WHEN** an event is created or sent only in test sources
- **THEN** there is no edge

### Requirement: Event classes of the same simple name are different
If the sent and handled event classes of a Java project include different classes with the same simple name, their queues SHALL have the qualified names of the classes. Two classes SHALL count as different if one module declares both, or if one of them is sent by one module and handled by another. Otherwise they SHALL count as copies of one event.

#### Scenario: Two classes FlightUpdated
- **WHEN** A sends `lib.ev.FlightUpdated`, B handles that class and C handles `lib.old.FlightUpdated`
- **THEN** A links to B and not to C

#### Scenario: Copies of one event
- **WHEN** A sends its own class `a.FlightUpdated`, B handles its own class `b.FlightUpdated`, and no other class of that name exists
- **THEN** A links to B

### Requirement: Java Kafka messages that carry their topic
Creating a `ProducerRecord` of `org.apache.kafka` in Java code outside of tests SHALL be a Kafka producer for the first argument of the constructor. So SHALL `setHeader(KafkaHeaders.TOPIC, topic)`, with the `KafkaHeaders` of `org.springframework.kafka`, for its second argument. The producer SHALL belong to the code that names the topic. A `send` SHALL be a producer of its own only if it takes the topic as an argument. A record SHALL NOT count if its result is dropped, or if it initializes a local variable that is never read as a whole. Any other record SHALL count, also one that is only logged.

#### Scenario: Record of a plain client
- **WHEN** A calls `producer.send(new ProducerRecord<>("orders", key, m))` on a `KafkaProducer`, and B listens to `orders`
- **THEN** A has one producer, for `orders`, and links to B

#### Scenario: Record from elsewhere
- **WHEN** a record is sent from a local variable, from a field or as the result of a project method
- **THEN** there is one producer, for the topic of the record

#### Scenario: Wrapper
- **WHEN** a method sends `new ProducerRecord<>(t, m)`, and two services call it with different values for its parameter `t`
- **THEN** each service is a producer for its own topic only

#### Scenario: Topic header
- **WHEN** A sends `MessageBuilder.withPayload(m).setHeader(KafkaHeaders.TOPIC, "orders").build()` with a `KafkaTemplate`
- **THEN** A has one producer, for `orders`

#### Scenario: Record that is not sent
- **WHEN** a method creates a record in a local variable and only reads `r.topic()`
- **THEN** there is no producer

#### Scenario: Project class of that name
- **WHEN** `ProducerRecord` is imported from a package of the project
- **THEN** there is no producer

#### Scenario: Only test code creates the record
- **WHEN** a record is created only in test sources
- **THEN** there is no producer

### Requirement: An unresolved placeholder is no destination
A placeholder without a value in a message destination SHALL stay in the text of the edge as in the source. It SHALL NOT be replaced by its key.

#### Scenario: Key equal to a topic
- **WHEN** a service sends to `${app.topic}` without a value, and another one consumes from the topic `app.topic`
- **THEN** neither tool links them

### Requirement: Attributes as arguments of a wrapper
A message destination that a method passes to another function as an attribute of its object, as in `emit(self.topic, v)`, SHALL have the values of the objects that the method can run on, also beside a value that the caller of the method passes. Values of different objects SHALL NOT be combined.

#### Scenario: Topic of the object
- **WHEN** `C("orders").send(v)` runs `emit(self.topic, v)` and `emit(topic, v)` runs `producer.send(topic, v)`
- **THEN** the only destination is `orders`

#### Scenario: Topic of the object and the call
- **WHEN** `producer.send(self.topic + end, v)` runs for `C("a").join("x", v)` and `make("b").join("y", v)`
- **THEN** the destinations are `ax` and `by`, not `ay` or `bx`

### Requirement: Exchanges and bindings of the Java RabbitMQ client
In Java, `exchangeDeclare` with a literal type or a `BuiltinExchangeType` SHALL declare an exchange of that type, and `queueBind(queue, exchange, key)` SHALL be a binding. In a loop over an array, `List.of`, `Set.of` or `Arrays.asList`, in place or in a variable that gets exactly one value in the file, each element SHALL give a binding, at most 256 for one call. If the list is not known, the binding SHALL keep the name of the loop variable as an unresolved value. An empty routing key SHALL be none, for bindings and messages.

#### Scenario: Keys from a list
- **WHEN** a service has `BINDINGS = List.of("order.accepted", "courier.*")` and runs `for (String b : BINDINGS) channel.queueBind(QUEUE, EVENTS, b)` on a topic exchange
- **THEN** a message with key `courier.assigned` to that exchange reaches the consumer of the queue

#### Scenario: Changed list
- **WHEN** the file also has `BINDINGS[0] = load()`
- **THEN** no element gives a binding

#### Scenario: Unknown key
- **WHEN** a wrapper publishes to a topic exchange with a key that no caller tells
- **THEN** it has no link to a queue bound with a pattern such as `order.*`

### Requirement: Queue variables in Java
A Java variable that only gets `queueDeclare("q", ..).getQueue()` SHALL stand for the queue `q` in bindings and consumers of its file, and for a queue that the server names if `queueDeclare` has no argument or an empty name. A queue that the server names SHALL be another one for each variable and file, and SHALL NOT link two services.

#### Scenario: Same variable name in two services
- **WHEN** two services bind `queue = ch.queueDeclare().getQueue()` to one exchange with the keys `a` and `b`
- **THEN** a message with key `a` reaches only the first

### Requirement: Go publish wrappers of one name
In Go, `PublishWithDeferredConfirm` and `PublishWithDeferredConfirmWithContext` SHALL send a message like `Publish` and `PublishWithContext`. If callers give the exchange or key of a RabbitMQ message or binding to a method, their values SHALL count unless a package that calls it, or one that is imported from there, has another method of that name.

#### Scenario: Two services with their own publish method
- **WHEN** two services each have a method `publish(ctx, key, body)`, and one calls it with `"courier.assigned"`
- **THEN** only that service sends `courier.assigned`

#### Scenario: Two methods in one package
- **WHEN** the package has a second type with a method `publish`
- **THEN** the key stays unresolved

### Requirement: Python tables of functions
In Python the call of an entry of a dictionary that the same file declares, `TABLE[key](x)` or `TABLE.get(key)(x)`, also through a local variable that is bound once, SHALL have the values that each function in the dictionary returns. A `None` or unknown value, and an entry that is no known function, SHALL add nothing. If code in the file changes the dictionary, binds its name again or gives it a second name, the call SHALL be unknown. A literal key SHALL select its entry. A dictionary with more than 64 entries SHALL be unknown. Which variable a name is SHALL follow the scopes of Python.

#### Scenario: Handler returns the key
- **WHEN** `HANDLERS = {"a": placed}`, `placed` returns `"order.placed"` or `None`, and a function runs `handler = HANDLERS.get(key)` and `channel.basic_publish("events", handler(m), b"")`
- **THEN** the message goes to `events` with the key `order.placed` only

#### Scenario: Several entries
- **WHEN** the dictionary also has a function that returns `"stock.low"`, and a lambda
- **THEN** the keys are `order.placed` and `stock.low`

#### Scenario: Function outside of the table
- **WHEN** a function that returns `"order.late"` is not in the dictionary
- **THEN** no message has this key

#### Scenario: Changed table
- **WHEN** the module runs `HANDLERS["b"] = other`
- **THEN** the key stays unresolved

#### Scenario: Tables of one name
- **WHEN** a module has a `HANDLERS`, and a class or a parameter in it has the same name
- **THEN** each call uses the one that its function sees

#### Scenario: Nested calls end
- **WHEN** a call through a table is an argument of another one, 30 levels deep
- **THEN** the analysis ends at once and the key is unresolved

### Requirement: Routing keys that are known in part
In Java and Python the mark of an unresolved routing key SHALL have a `known_part` if the message is a RabbitMQ one that is sent to an exchange and at least one letter or digit of the key is known: its text with `{?}` for each part without a value. `+`, f-strings, `String.format`, `.format()` and `%` SHALL count, also in local variables, helpers and the arguments of the project's own publish methods. The field SHALL keep its source text. A key with several possible texts SHALL give a message for each, and an alternative of which nothing is known one without a `known_part`. A value that an object of the caller gives SHALL count before an open part. The sum of two numbers and a Java specifier that changes the text, such as `%02d` or `%S`, SHALL have no value. Bindings, queues, exchanges and topics SHALL have no `known_part`.

#### Scenario: Computed end
- **WHEN** a service sends with the key `"stock." + level` and `level` has no value
- **THEN** the key is unresolved and its `known_part` is `stock.{?}`

#### Scenario: Passed to a wrapper
- **WHEN** `publish(key)` sends with `"v1." + key`, and a caller passes `"stock." + level`
- **THEN** the `known_part` is `v1.stock.{?}`

#### Scenario: Nothing is known
- **WHEN** the key is `a + "." + b` and neither has a value
- **THEN** the mark has no `known_part`

#### Scenario: Two texts
- **WHEN** the key is `"order.placed"` or `"stock." + level`, as a condition decides
- **THEN** one message has the known key `order.placed` and one the `known_part` `stock.{?}`

#### Scenario: Changed number
- **WHEN** the key is `String.format("shard.%02d", SHARD)` or `"shard." + (SHARD + 1)`, and `SHARD` is 2
- **THEN** the `known_part` is `shard.{?}`

### Requirement: Routing keys that are known in part in Go
In Go the mark of an unresolved routing key SHALL have a `known_part` if the message is a RabbitMQ one that is sent to an exchange and at least one letter or digit of the key is known: its text with `{?}` for each part without a value. `+`, `+=` and `fmt.Sprintf` with `%s`, `%v` and `%d` SHALL count, also in local variables, with constants and in the arguments of functions and methods that send. The name of a variable or field SHALL never be known text. The field SHALL keep its source text. A key with several possible texts SHALL give a message for each. A key that is known as a whole through its callers SHALL have that value. The callers SHALL be the calls that count as callers of a Go function that sends. What was known of a variable SHALL be forgotten after `&key`. Urls, topics, and messages of other brokers SHALL have no `known_part`.

#### Scenario: Computed end
- **WHEN** a service sends with the key `"order.external." + f.Type`
- **THEN** the `known_part` is `order.external.{?}`

#### Scenario: Passed to a method
- **WHEN** `publish(ctx, key)` sends with `"v1." + key`, one caller passes `"stock." + s` and another one `"low"`
- **THEN** one message has the `known_part` `v1.stock.{?}` and one the key `v1.low`

#### Scenario: Changed variable
- **WHEN** the key is a variable with `"stock." + s` that is set to `strings.Replace(key, "stock", "x", 1)` before the message
- **THEN** the mark has no `known_part`

#### Scenario: Width
- **WHEN** the key is `fmt.Sprintf("shard.%03d", 7)`
- **THEN** the `known_part` is `shard.{?}`

#### Scenario: Parameter of a closure
- **WHEN** a closure in `publish(key)` has a parameter `key` of its own and sends with it
- **THEN** it gets no value that a caller passes to `publish`

#### Scenario: Method of the same name
- **WHEN** `publish(key)` of a type sends with `"v1." + key` and another type of the package has a method `publish` too
- **THEN** the `known_part` is `v1.{?}`, whatever callers pass

#### Scenario: List of arguments
- **WHEN** the key is `fmt.Sprintf("stock.%s.a%s", parts...)`
- **THEN** the mark has no `known_part`

### Requirement: Callers of a Go function that sends
In Go a call SHALL NOT count as a caller of a function or method that sends or reads messages, or of one that calls it, if it surely runs another one: a method of another type, also an embedded one, or a function of another package. The type of the receiver SHALL be certain for that: exactly one other type of the project, or a pointer to a library type, a literal of one or the result of a library function that gets no value of the project or of an unknown type. Otherwise the call SHALL count by its name and number of arguments, also for an interface, a type that files declare differently, or a method whose receiver is an alias.

#### Scenario: Client of a library
- **WHEN** `(b *Broker) Publish(ctx, key, body)` sends a message and the service also calls `rdb.Publish(ctx, "stock.low", nil)` of a `*redis.Client`
- **THEN** no message has the key `stock.low`

#### Scenario: Interface of the project
- **WHEN** `p.Publish(ctx, "stock.low", nil)` is called on a `Publisher`, an interface of the project with that method
- **THEN** a message has the key `stock.low`

#### Scenario: Value through a library function
- **WHEN** `lo.Must(NewBroker(url)).Publish(ctx, "stock.low", nil)` is called and `NewBroker` is a function of the project
- **THEN** a message has the key `stock.low`

#### Scenario: Function of another package
- **WHEN** `Send(ctx, c, key, body)` sends a message and a file calls `other.Send(ctx, c, "stock.low", nil)` of an imported package
- **THEN** no message has the key `stock.low`

### Requirement: RabbitMQ bindings in loops over fields in Go
In Go a call of `QueueBind` in a loop over a table that a struct field keeps SHALL give one binding for each entry whose key is known, if the table can be followed to a literal through methods, constructors, struct literals, parameters, variables and package variables. A constant prefix of the key SHALL be part of it. Queue, exchange and key of one struct SHALL stay together. If a struct or caller is not known, the binding SHALL stay as it was beside the known ones. If code can change the table, if a condition or a library function comes before the binding in the loop, or if it is not known which queue belongs to which keys, the binding SHALL only stay as it was. Loops over other tables SHALL be as before. The names of handlers SHALL never matter.

#### Scenario: Map in a field
- **WHEN** `consume(handlers)` keeps the map in `b.handlers`, a loop `for key := range b.handlers` binds the queue with `key`, and a caller passes a map with the keys `order.placed` and `stock.*`
- **THEN** there is a binding for `order.placed` and one for `stock.*`

#### Scenario: Two structs
- **WHEN** one struct has the queue `q1` and a map with the key `a`, and another one `q2` and a map with the key `b`
- **THEN** `q1` is bound with `a` only and `q2` with `b` only

#### Scenario: Unknown map
- **WHEN** the map is the result of `load()`
- **THEN** the binding is the same as without this rule

#### Scenario: Changed map
- **WHEN** `delete(handlers, "a")` or `b.handlers["b"] = h` runs on the map
- **THEN** the binding is the same as without this rule

#### Scenario: Skipped entry
- **WHEN** the loop has `if skip { continue }` before the binding
- **THEN** the binding is the same as without this rule

### Requirement: RabbitMQ edges in loops in Java
In Java a call of `exchangeDeclare`, `queueBind` or `basicConsume` in a `for` loop or a `forEach` lambda over a known list SHALL count once for each element, and each field that is the variable of the loop SHALL have the same element. A list is known if it is an array, `List.of`, `Set.of` or `Arrays.asList`, also of one array constant, or a variable or constant that only ever holds one of them. If `set` or `replaceAll` changes the list or if the loop assigns its variable, the edge SHALL stay as it was. A consumer SHALL also keep the name of its queue variable unless the file binds all its queues, binds none with that name, and gives the variable to no other method. The type of an exchange SHALL also be read from a final field or a local variable that the call sees in its file. Other brokers and HTTP calls SHALL be as before.

#### Scenario: Array constant in a list
- **WHEN** a loop over `Arrays.asList(KEYS)` binds a queue and `KEYS = {"a", "b"}`
- **THEN** there is a binding for `a` and one for `b`

#### Scenario: Helper that binds
- **WHEN** a loop over `QUEUES` runs `bind(ch, q)` and consumes `q`
- **THEN** there is a consumer for each queue and one for `q`

#### Scenario: Consumers in a second loop
- **WHEN** one loop over `QUEUES` binds the queues and another one consumes them
- **THEN** each queue has its own consumer

#### Scenario: Exchange declared in a loop
- **WHEN** a loop over `List.of("events", "more")` declares each as a direct exchange
- **THEN** both have the type direct, and the binding key `order.*` is no pattern

#### Scenario: Changed list
- **WHEN** the list is filled by `add`, or an element is set
- **THEN** the edge has no value from it

#### Scenario: Changed variable
- **WHEN** the loop runs `k = "v1." + k` before the binding
- **THEN** the binding is not one for the elements of the list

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
