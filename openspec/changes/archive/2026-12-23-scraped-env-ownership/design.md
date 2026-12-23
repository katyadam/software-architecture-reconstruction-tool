# Design

## Order

For one source file, best first:

1. Env files in the directories from the source file up to the service directory, and what compose sets for that directory, also by a name that no other configured service has.
2. Env files elsewhere in the service, the one that shares more directories with the source file first.
3. Compose blocks matched by a service name further down (`app` in `z/app/`), as common names are no proof.
4. Owners above the service directory.

Equal ones follow the existing rule: file priority, then path order. Example files stay the last source. A compose block names its own service, so its place in the tree says nothing: it never counts as "elsewhere in the service".

## Service directory

`base_match` finds it, the deepest one wins, as for source files. An env file belongs to the service whose directory is nearest, so an outer service and a nested one do not share files by this rule. A match counts only if it ends below the project root; otherwise a folder above the project named like a service would make every env file its own. Attribution of source files does not have this check (issue #212).

A settings field takes a prefixed name from a file elsewhere in the service only if no owner has the exact name: `POSTGRES_HOST` in `z/docker/postgres.env` is no `host`.

## What does not count

`z/tests/.env` and `z/config/integration-test.env` hold values for tests, `z/config/.env.example` shows what a value may look like, and `http://${HOST}` is not a value yet. Used for `z/src`, each would replace the right default of `os.getenv`. For these the old rule stays: they count only at or below their own directory.

## One environment per service

An imported constant that reads the environment is given only to files with equal variables. If the distance to the source file decided between files elsewhere in the service, two files of one service would differ. So for `os.getenv` and the like the existing rule (priority, path) decides between those, and the distance only for settings fields and constants.

## Placement

| Piece | Where |
| --- | --- |
| Service directory of a path | `env-scraper/src/kubernetes`, which already holds the configured services |
| Exact name before prefixed | `extractor-runtime/src/pipeline/pass3/constants.rs` |
| Ranking | `env-scraper/src/scoped.rs`, `own`, the one place all lookups go through |
