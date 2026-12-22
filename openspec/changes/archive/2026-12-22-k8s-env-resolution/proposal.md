# Proposal

## Why

Python services read hosts and topics with `os.environ.get('CONTROL_TOPIC')`, and the value lives in a Kubernetes ConfigMap (#140). No tool read it. Two services with different topics were linked because the source text was equal, and calls such as `urlopen(Request('http://' + backend + '/...'))` had no host.

## What Changes

- `env-scraper` reads Kubernetes workloads: `env.value`, `valueFrom.configMapKeyRef` and `envFrom.configMapRef`, into the ConfigMap of the same manifest tree. Kustomize overlays only fill keys the base leaves out.
- A container belongs to a configured service when its name, image or workload names exactly one service.
- An env lookup in code takes the value of the service that runs the code. `agentic` does this always, `cli` only with `--scrape`.
- A service that no manifest deploys takes the values another service sets in code for the containers it launches (`"env": [{"name": .., "value": ..}]`).
- Without a deployed value the scraped compose and dotenv values of the service count, `.env.example` last, then the default in the code.
- Python: `urlopen(url)` and `urllib.request.Request(url)` are REST calls, also at module level. Values returned as a tuple are followed. Class-based Django views get the methods they serve.

## Capabilities

### New Capabilities
- `deployment-env-values`: Which deployed value an environment lookup in code reads.

### Modified Capabilities
- `python-restcall-targets`: urllib calls, unpacked tuples and methods of class-based Django views.

## Impact

- Code: `env-scraper`, `statix`, `python-extractor`, `extractor-runtime` pass 3, `cli`, `agentic-cli`.
- `cli` without `--scrape` reads no deployment, as before. The urllib, tuple and Django rules apply to it too.
- Not covered:
  - Helm templates and `${VAR}` values: no value.
  - Pydantic fields without a default and the `environs` package.
  - Services that share only an unresolved expression are still linked (#173).
