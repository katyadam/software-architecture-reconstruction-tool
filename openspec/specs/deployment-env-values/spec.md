# deployment-env-values Specification

## Purpose
Which deployed value an environment lookup in code reads, and when it stays unresolved.

## Requirements

### Requirement: Env lookups read the deployed value
The extractor SHALL resolve an environment lookup in code to the value that the reading service's Kubernetes container sets with `value`, `valueFrom.configMapKeyRef` or `envFrom.configMapRef`. The deployed value SHALL win over a default in the code. `agentic` SHALL read the deployment always, `cli` only with `--scrape`. A name from the user's constants file SHALL win over both.

#### Scenario: Same variable, different values
- **WHEN** services `alpha` and `beta` read `os.environ.get('TOPIC')` and their ConfigMap keys hold `a-topic` and `b-topic`
- **THEN** each reads its own topic and they are not linked

#### Scenario: Same variable, same value
- **WHEN** the deployed values of a producer and a consumer are equal
- **THEN** they are linked on the topic name

#### Scenario: Default in the code
- **WHEN** a service reads `os.getenv('TOPIC', 'dev')` and its container sets `TOPIC` to `prod`
- **THEN** the value is `prod`

### Requirement: Container owner
A container SHALL belong to a configured service when its container name, image name, or the name of a workload with only that container equals the service's name, directory name or URL host. A name that several services have SHALL stand for none. If the names stand for several services, the container SHALL give no value. A kustomize patch SHALL NOT be matched by its workload name.

#### Scenario: Ambiguous owner
- **WHEN** a container is named like service `alpha` and its image like service `beta`
- **THEN** neither service gets a value from it

### Requirement: Base before overlays
Overlay values SHALL count only for names the base leaves out. Different values on the deciding level SHALL leave the lookup unresolved, also when the code has a default.

#### Scenario: Overlay conflict
- **WHEN** the base ConfigMap lacks a key and two overlays set it differently
- **THEN** the lookup stays unresolved

#### Scenario: Base decides
- **WHEN** the base sets a key and an overlay sets another value
- **THEN** the lookup reads the base value, also when the base sets it with a generator

### Requirement: No secret values
The extractor SHALL NOT read `kind: Secret` documents. A name set from a secret SHALL stay unresolved unless a dotenv file of the service gives a value.

#### Scenario: Secret reference
- **WHEN** a container sets `TOPIC` with `secretKeyRef` and the code has a default
- **THEN** the lookup stays unresolved

### Requirement: The reading service decides
A lookup declared in one service SHALL NOT bring that service's value into another service.

#### Scenario: Constant of another service
- **WHEN** `alpha` declares `TOPIC = os.environ.get('TOPIC')` with deployed value `a-topic` and `beta`, which has no deployed value, publishes to a name that resolves to that constant
- **THEN** `beta` does not publish to `a-topic`

#### Scenario: Shared module
- **WHEN** a module outside all service directories declares `HOST = os.environ.get('HOST', 'dev')` and `alpha`, deployed with `HOST=beta:80`, imports it
- **THEN** `alpha` reads `beta:80`

### Requirement: Dotenv fallback
Without a deployed value a lookup SHALL read the service's own compose or dotenv value, and files such as `.env.example`, `.env_example` and `.env-sample` after all others.

#### Scenario: Example file
- **WHEN** only `.env.example` in the project root sets `TOPIC`
- **THEN** lookups of `TOPIC` read that value

#### Scenario: Underscore in the name
- **WHEN** only `.env_example` in the project root sets `TOPIC`
- **THEN** lookups of `TOPIC` read that value

### Requirement: Containers launched by code
A service without a manifest SHALL read the values that code of another service sets for a container it launches, when the service reads at least half of the names in that container's list and all such lists agree.

#### Scenario: Job started by a service
- **WHEN** `api` starts a job with `"env": [{"name": "TOPIC", "value": settings.TOPIC}]`, its own `TOPIC` is deployed as `jobs`, and only `worker` has no manifest and reads `TOPIC`
- **THEN** `worker` reads `jobs`

### Requirement: Constants without a known value are unknown
In a REST target, a Python constant that is declared as an environment lookup without a known value SHALL be a hole, as the lookup inside the call is. The name of the constant or of the variable SHALL NOT count as text of the URL. A deployed value, a default in the code and a known alternative with the same path SHALL win over the hole. Message destinations SHALL stay unresolved.

#### Scenario: Unknown base
- **WHEN** a service has `B = os.environ["BETA_URL"]`, nothing sets the variable, and it requests `B + "/items"`
- **THEN** the call matches by the path `/items`

#### Scenario: Deployed value
- **WHEN** the deployment sets `BETA_URL` to `http://beta:8080`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Known alternative
- **WHEN** a function has `b = B or "http://beta:8080"` and requests `b + "/items"`
- **THEN** the only target is `http://beta:8080/items`

#### Scenario: Known text beside the hole
- **WHEN** a function has `u = B + "/v9"` and requests `u + "/items"`
- **THEN** the call matches `/v9/items`, not `/items`

#### Scenario: Default that is a name
- **WHEN** the constant is `os.getenv("BETA_URL", DEFAULT)`
- **THEN** it is no hole
