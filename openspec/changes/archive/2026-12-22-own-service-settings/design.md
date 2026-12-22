# Design

## Context

`env_scraper::scrape` returned a flat name -> value map. The settings lookup and the evaluation environment both read it, so neither could tell whose value it was.

## Goals / Non-Goals

**Goals:**
- A service reads its own value, on every run.
- Without an own value the result stays as before: the merged project-wide value.

**Non-Goals:**
- Reading pydantic's `env_prefix`.
- Following `env_file:` in compose files.

## Decisions

- **Ownership comes from the files, not the configuration.** A dotenv file belongs to its directory. A compose block belongs to its build context, or to the directory below it named like the service. An image-only block is matched by name below the compose file, else it belongs to no source file. Names such as `app` are common, so a match by name never outranks an env file in the service itself.
- **Nearest owner first, exact name second.** Setting fields are matched by name suffix (`MDS_CDS_URL` for `cds_url`), so an exact name elsewhere is weaker evidence than a prefixed name in the service itself.
- **User constants keep priority.** A name from the constants file is never replaced by a scraped value, and its exact name wins for setting fields.
- **Only contested names go into the per-file attributes.** Names with one value stay in the shared map. Copying all names into every file would cost files x names.
- **Import candidates match whole path components.** `x_settings.py` no longer satisfies `import settings`.

## Placement

- Entry owners and per-file lookup: `env-scraper/src/scoped.rs`, `env-scraper/src/parsers/docker_compose.rs`.
- Setting field lookup: `extractor-runtime/src/pipeline/pass3/constants.rs`, `pass_attr.rs`. Language-neutral.
- Import choice: `statix/src/import_graph.rs`.
- Class constants: `extractor-runtime/src/pipeline/pass2/constants.rs`, `pass3/env.rs`.

## Risks / Trade-offs

- [An env file beside the sources, such as `svc/config/.env`, owns nothing in `svc/src`] -> The merged value is used, as before.
- [A service's own test value, such as `PYTEST_AS_URL`, can match a field by suffix] -> Accepted. The lowest name decides between equal owners.
