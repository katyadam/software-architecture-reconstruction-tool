## ADDED Requirements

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
