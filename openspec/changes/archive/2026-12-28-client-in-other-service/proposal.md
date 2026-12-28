# Proposal

## Why

`omega` imports a client class from the folder of `alpha` and runs it with its own address. The agentic tool gives the edge to that address to `alpha`, because the file is in its folder (#311). The same holds for topics of producers and consumers. For a function that gets the address as a parameter, the edge is lost.

## What Changes

- A call or message in the folder of `alpha` whose address comes only from files of `omega` belongs to `omega`.
- `alpha` keeps what it gives itself, what its own code contains, and each address that it can still use.
- Each result knows whether its value would be another one without what the makers of the object give.

## Capabilities

### New Capabilities

### Modified Capabilities
- `service-attribution`: code in the folder of one service that another one runs.

## Impact

- Output: only `agentic`. `cli` attributes nothing by imports, by decision.
- Java and Python. Go has no origins of values, so nothing changes there.
