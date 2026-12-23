# Tasks

## 1. Mark unresolved destinations

- [x] 1.1 Add `unresolved` to `MessageEdge`; old files still load
- [x] 1.2 Set the marks in Pass 3 and for Spring placeholders
- [x] 1.3 Name the definition for Java, Go and imported constants
- [x] 1.4 Resolve Go package constants and Java class constants
- [x] 1.5 Read `.env_example` files

## 2. Use the marks

- [x] 2.1 `agentic`: no link on unresolved text
- [x] 2.2 `cli`: mark the link; drop it with `--scrape`

## 3. Verification

- [x] 3.1 Tests for topic, queue, exchange and routing key; they fail on the base commit
- [x] 3.2 Run the checks for all touched crates
- [x] 3.3 Compare base and fix binaries on a small fixture with a decoy service
