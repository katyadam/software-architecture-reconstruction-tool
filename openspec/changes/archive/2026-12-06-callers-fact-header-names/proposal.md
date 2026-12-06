## Why

The shared `callers` code fact has never found a caller for Java or Python. It compares the callee's bare name (`doPreserve`) with the enclosing callable's stored name, and the Java and Python extractors store a full header there:
- Java: `Response doPreserve(String url, HttpEntity requestParam)`
- Python: `fetch_case(self, case_id)`

Only Go stores a bare name. The unit fixture also used a bare name, so no test caught it.

Measured in the Jev session logs, the share of `callers` fetches that found anything:
- empaia: 0 of 134
- train-ticket Java: 0 of 4
- polyglot Java and Python: 0 of 22
- polyglot Go: 8 of 8

One train-ticket false positive comes from this. `wait-order -> contacts` was picked at 0.51; the oracle edge is `wait-order -> preserve`. The fact that settles it is in the caller (`service_url = getServiceUrl("ts-preserve-service")`), one hop from the REST call, and Jev never saw it.

## What Changes

- `callers` matches call sites against the bare name taken from the enclosing callable's header: the text before `(`, then its last whitespace-separated token. This works for Java, Python and Go headers alike. Decorator calls never match. A call site must be in the subject's file, in a file that imports it, or, for Java and Go, in the same directory (package). Without these filters, empaia `get`/`post` methods matched every `app.get(...)` route decorator and same-named client call: 41 of 85 facts hit the 5-site cap, median 70 lines, max 504.
- Each call site also shows the body of the calling function, read from the source. Every line from the start of the function down to the call line is shown. If that is under 40 lines, lines after the call are added until 40 lines or the end of the body. A cut after the call is marked. At most 5 call sites are listed; more are counted, not shown. With the body, Jev can follow the value passed in, for example `String service_url=getServiceUrl("ts-preserve-service");` in `run()`.
- The facts test fixture uses a real Python header. Pipeline tests on IR from the real Java and Python extractors cover both parts.
- **BREAKING** (output): `callers` fact bodies change for Java and Python. DDFA shares the facts, so its baseline prompts change too. Agentic prompt hashes change, so earlier Jev replay logs no longer replay.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agentic-tools`:
  - Add a requirement for what `callers` returns: header-name matching and the calling function's body down to the call line, plus lines after it up to 40.
  - Change "Code facts shared with the baseline", whose "DDFA unchanged" scenario only held because `callers` was broken.

## Impact

- Code:
  - `extractor-runtime/src/pipeline/facts/callers.rs` holds the fix.
  - `extractor-runtime/src/pipeline/facts/test_fixtures.rs` gets the real Python header.
  - The new test is `extractor-runtime/tests/pipeline/callers_fact.rs`.
- Consumers: the agentic Jev matcher, through `agentic-tools`, and the baseline DDFA residual resolution. No API or dependency changes.
- Evaluation: the baselines move. Re-measuring needs fresh `--jev` runs:
  - empaia: about $0.24
  - train-ticket and polyglot: about $0.07 together

  Each paid run needs the user's approval first.
