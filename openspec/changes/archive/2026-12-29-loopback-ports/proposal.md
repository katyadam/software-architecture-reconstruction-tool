# loopback-ports

## Why

A literal `http://localhost:8081/items` counts as a call of the caller to itself, so it has no edge.
The same address from a property is dropped as "says nothing", so the call links to every service
with the path. The port tells the service in both cases (#166).

## What Changes

- `agentic`: a port on the local host that exactly one service has names this service.
- A service has the ports of its configured urls and the `server.port` of its modules. 8080 counts only if the
  ports of all services are known, because it is the default of most servers.
- `cli` does not change.

## Placement

- `java-extractor/.../properties/server_port.rs`: the port of a Spring module.
- `extractor-runtime/src/pipeline/local_ports.rs`: port -> its one service. Neutral.
- `java-extractor/.../spring_values.rs`: keeps the value of a loopback setting whose port tells a service.
- `agentic/matcher/src/services.rs`: the ports as urls, so that the host rules that exist apply.

## Impact

Ports from compose files, `EXPOSE`, `PORT` and server calls in code are not read. A loopback default
of an environment variable, one without a scheme and one that a constructor passes on are dropped as
before. A module whose settings differ by profile in one file has no known port.
