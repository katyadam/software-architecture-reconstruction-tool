# Proposal

## Why

When several services define a setting with the same name, a service can read the value of another service, and some of these picks changed between runs (issue #101). Four lookups were at fault:

- Scraped env values were merged into one project-wide map, so one value per name survived.
- `from app.settings import settings` resolved to the first matching file in hash map order, in any service.
- A class constant such as Java's `private static final String BASE` was replaced by the first `BASE` of the project.
- A name declared at module level and in a class of one file was picked in hash map order.

## What Changes

- Scraped env entries remember the directory or compose service they configure. A file reads the value of its nearest owner.
- An import that matches several files resolves to the one nearest to the importer.
- A file's own class constant wins over a same-named constant of another file.
- A constant declared twice in one file takes the module-level value, then the first class by name.
- Services and connections in `sdg.json` and links in `context_map.json` are written in sorted order.

## Capabilities

### New Capabilities
- `setting-value-ownership`: Which of several same-named setting values a source file reads.

### Modified Capabilities

## Impact

- Code: `env-scraper`, `statix` import graph, `extractor-runtime` passes 2 and 3 and config routes, `cli`, `synthesizer` builders.
- API: `cli::get_all_code_elements` takes the scraped env as its own argument.
- Not covered:
  - Go constants shared between files of one package still use the project-wide value.
  - Java constants read through their class (`Constants.BASE`) stay unresolved, as before.
