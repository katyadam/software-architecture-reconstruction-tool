## Context

`callers` lives in `extractor-runtime/src/pipeline/facts/callers.rs`. It works in three steps:
1. It finds the enclosing callable with `ProjectIR::enclosing_callable(file, function_hash)`. That lookup works for all three languages.
2. It uses `metadata.name` as the name to match.
3. It keeps every call statement in the scoped files whose `strip_args(function_name)` has `name` as its last dot segment.

A probe on IR from the real extractors showed what each side holds.

| Language | Callable `metadata.name` | Call `function_name` | Call `enclosing_function_name` |
|---|---|---|---|
| Java | `Response doPreserve(String url, HttpEntity requestParam)` | `doPreserve(service_url, null)` | `void run()` |
| Python | `fetch_case(self, url)` | `self.fetch_case` | `run(self) -> Any` |
| Go | `fetch` | (bare) | — |

Each Java and Python `ParsedCallStatement` also carries `function_span`, the byte span of its enclosing function, and `call_span`. `site::read_span(file, span)` already reads such spans from disk; the subject's own snippet uses it. Go call statements may have no `function_span`.

## Goals / Non-Goals

**Goals:**
- `callers` finds call sites for Java and Python, and Go keeps working.
- Each call site carries the calling function's source, so Jev can follow the value passed in over any number of local steps, branches or field writes.
- Everything that can set the passed values is shown: all lines from the function start to the call.
- Output after the call is bounded: total body lines reach 40 only by adding lines after the call. Sites are capped at 5.

**Non-Goals:**
- No change to the extractors' stored names. The mangled-name callable map depends on full headers.
- No following into the caller's callers. One level up only.
- No narrowing by receiver object or inferred type. Visibility (same file, importer, package) is the filter.
- The own-service guard's evidence tools stay the same. Adding `callers` to them is a separate decision, made after measuring.

## Decisions

1. **Bare name in the facts layer, not in the extractors.**
   - Use `bare_name(header)`: the text before `(`, trimmed, then its last whitespace-separated token. This is the same rule as Go's `simple_callable_name`.
   - It handles `void run()`, `Response doPreserve(...)`, `<T> List<T> f(...)` and `fetch_case(self, x)`.
   - A header with no `(` returns its own last token, so a Go bare name passes through unchanged.
   - Alternative rejected: normalise names in every extractor. That touches three crates and the mangled maps, and risks the whole resolution pipeline for a facts-only bug.

2. **Calling function's body, capped, in place of argument values.**
   - Read the caller's `function_span` with `read_span`. Print it under the call-site line, indented.
   - Lines from the function's first line through the call line (from `call_span`) are always shown, however many there are. If that is under 40 lines, lines after the call fill up to 40 or the body end. Lines left out after the call get one `...` line.
   - Sites: non-test files first, then test files, each sorted by call line. The first 5 are shown, then `... N more call sites`. Bodies are read only for the 5 shown.
   - No span: the call-site line alone, as today.
   - Alternative rejected: one-hop values from the `assignments` map. They stop at the first local, miss branches and field writes, and depend on each extractor's scope keys. The body needs no per-language logic.
   - Alternative rejected: a window of at most 30 lines before the call. It can cut off the assignment that sets the argument, which is the reason the fact exists.
   - Deferred: a tool that lets Jev ask for more lines after the call. Add it if the re-measure shows sessions that need code after a long prefix.
   - Alternative rejected: an uncapped body. Long methods and common names would blow up session tokens, and DDFA's local models have small contexts.

3. **Visibility filter, plus no decorators.**
   - The first re-measure showed bare names matching too broadly on empaia. Methods named `get`, `post` and `delete` matched every FastAPI route decorator and every same-named client method.
   - Decorator calls are skipped by their `is_decorator` flag.
   - A call site is kept if its file is the subject's file, or has a resolved import whose `source_file` is the subject's file (from `import_graph`).
   - For Java and Go it is also kept from the same directory: their packages are visible without imports. Python is not given this rule. A `clients/` folder of sibling modules all calling `self._http.get(...)` would bring the noise back.
   - Alternative rejected: filter by the receiver's inferred type. Python receivers like `clients.aclass` are rarely typed in the IR, and it needs per-language logic.
   - A Java wildcard import (`import shop.service.*;`) does not resolve to a file, so it is matched on its package: `orig_module`, with dots as slashes, is a suffix of the subject's directory.
   - Go imports a package path, and the import graph does not resolve it to a file. The free check found that this dropped Go callers in other packages: non-empty Go facts fell from 8 to 2. So a Go file is also kept when one of its import paths (`Import.orig_module`) ends in `/<subject's directory name>`. Matching only the last segment is safe enough, because the scope is already a single service.
   - Known loss: callers that reach the method through a re-export (a `clients/__init__.py` that collects the clients) resolve to the package file and are dropped. The re-measure counts how many facts go empty.

4. **Tests on real extractor output.**
   - The bug survived because the fixture used a shape no extractor emits.
   - The new tests in `extractor-runtime/tests/pipeline/callers_fact.rs` build IR with `java_extract`, `python_extract` and `build_project_ir`, then fetch `Action::Callers`.
   - The unit fixture switches to the real Python header `fetch_case(self, case_id)`.

## Risks / Trade-offs

- **Common bare names match unrelated calls.** This was measured on empaia, and Decision 3 addresses it.
  - Mitigation: compare `callers` sizes and empty counts against the first re-measure.
- **Re-exported callers are lost.** See Decision 3.
- **Changed facts move every baseline.** Prompt hashes change for Java and Python sessions, so earlier replay logs miss and DDFA prompts differ.
  - Mitigation: re-run the three corpora fresh, after approval, and record the runs as a new baseline.
- **Overloads.** Same-named methods with different parameters all match.
  - This is accepted: the model sees the arguments and can tell them apart.
- **Bodies add misleading text.** For example, other REST calls or service names in log strings.
  - Mitigation: lines after the call stop at 40 in all. The re-measure shows whether precision drops.
- **The prefix has no cap.** A call deep in a several-hundred-line method brings the whole prefix.
  - Mitigation: report the longest `callers` fact per corpus in the re-measure. Add a cap only if one shows up.
- **The caps are guesses.** The values 40 and 5 are not measured.
  - Mitigation: they are constants in one place. Tune them after the re-measure, using token counts and scores.
