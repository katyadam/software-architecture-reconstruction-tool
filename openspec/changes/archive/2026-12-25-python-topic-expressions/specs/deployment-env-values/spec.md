## MODIFIED Requirements

### Requirement: Local lookups without a deployment
Where no deployment was read, an environment lookup in a Python function SHALL have the default in the code, as one at module level does. An empty default and a loopback address SHALL be no value. Where a deployment was read, a lookup in code that belongs to no service SHALL stay unknown. This SHALL hold for message destinations too, also for a constant that is declared as a lookup.

#### Scenario: Default in a function
- **WHEN** `cli` runs without `--scrape` and a function has `base = os.getenv("B_URL", "http://beta")` and calls `requests.get(f"{base}/items")`
- **THEN** the target is `http://beta/items`
