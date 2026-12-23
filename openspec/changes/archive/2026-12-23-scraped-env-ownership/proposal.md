# Proposal

## Why

With `cli --scrape`, an env file beside the sources of a service (`z/config/.env`, code in `z/src/`) does not count as the service's own, so a call can take the value of another service and go to the wrong one (issue #181).

## What Changes

- An env file anywhere in a configured service directory belongs to that service.
- It ranks below an env file in a directory above the source file, up to the service directory, and above everything outside the service.
- Env files for tests, example files and values with a variable in them are left out by this new rule.

## Capabilities

### New Capabilities

### Modified Capabilities
- `setting-value-ownership`: which scraped values belong to a service.

## Impact

- Code: `env-scraper`; the choice between exact and prefixed names in `extractor-runtime`.
- Output: same fields. `cli --scrape` reads the service's own value for settings and for environment variables. `agentic` changes for environment variables, which it always looks up.
- Files outside every configured service keep today's rule.
- Not covered: a project folder that is itself the service (`base_dir_path` equal to its name); see also issue #212.
