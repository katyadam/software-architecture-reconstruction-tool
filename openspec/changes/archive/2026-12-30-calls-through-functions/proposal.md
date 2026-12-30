# Proposal

## Why

- An HTTP call is missed if the function that sends it is passed on, as in Python `asyncio.to_thread(requests.get, url)` (issue #412 in part).

## What Changes

- Python: `asyncio.to_thread`, `run_in_executor`, `run_in_threadpool` and `functools.partial` give the call of the function that they get, as `executor.submit` did before.
- No new matching rule. The Java part of the issue, loops and lambdas over a known list, is a separate change.

## Impact

- `python-extractor`: `calls/indirect.rs`. Both tools, HTTP calls and messages.
- Jev input can change: there are more calls.
