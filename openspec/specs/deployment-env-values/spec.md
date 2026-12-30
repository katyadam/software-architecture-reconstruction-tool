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
Without a deployed value a lookup SHALL read the service's own compose or dotenv value, and files such as `.env.example`, `.env_example` and `.env-sample` after all others. Files for tests, such as `.env.test` and `test.env`, SHALL count as example files. An address of the own machine in a dotenv file, such as `http://localhost:8082`, SHALL come after all other values in scope and before those of example files. A value of an example file, or one of a dotenv file with an open variable, SHALL NOT replace a literal default in the code, unless the host of the default is the local machine (`localhost`, `127.0.0.1`, `0.0.0.0`, with or without scheme and port): such a default does not tell the service.

#### Scenario: Example file
- **WHEN** only `.env.example` in the project root sets `TOPIC` and the code has no default
- **THEN** lookups of `TOPIC` read that value

#### Scenario: Underscore in the name
- **WHEN** only `.env_example` in the project root sets `TOPIC` and the code has no default
- **THEN** lookups of `TOPIC` read that value

#### Scenario: Default against an example file
- **WHEN** code reads `os.getenv("B_URL", "http://b:8080")` and only `.env.example` or `.env.test` of the service sets `B_URL=http://d:8080`
- **THEN** the call goes to `http://b:8080`

#### Scenario: Default on the local machine
- **WHEN** code reads `os.getenv("B_URL", "http://localhost:8080")` and `.env.example` sets `B_URL=http://b:8080`
- **THEN** the call goes to `http://b:8080`

#### Scenario: Example file and compose value
- **WHEN** `.env.example` of the service and the compose block of the service set the same name
- **THEN** the lookup reads the compose value

#### Scenario: Env file of a developer
- **WHEN** `alpha/app.env` sets `BETA_URL=http://localhost:8082` and the compose file sets `BETA_URL=http://beta:8082` for `alpha`
- **THEN** `alpha` reads `http://beta:8082`

### Requirement: Variables in env files
`$NAME`, `${NAME}` and `${NAME:-default}` in a value of a dotenv file SHALL be filled in from the same file, in any order. Text in single quotes SHALL be kept. A value SHALL stay as written and count as open if a variable in it has neither value nor default, is part of a cycle or has the name of a secret. If the file sets a name twice, the last value SHALL be filled in. A variable that is only the port of a known host other than the local one SHALL NOT make the value open. A comment after a value SHALL NOT belong to it. User information of a URL SHALL be dropped when a variable is filled in.

#### Scenario: Variable of the same file
- **WHEN** `.env` has `H=b` and `B_URL=http://${H}:8080`
- **THEN** lookups of `B_URL` read `http://b:8080`

#### Scenario: Open value and a default
- **WHEN** `.env` has only `B_URL=http://${H}:8080` and the code has the default `http://b:8080`
- **THEN** the lookup reads `http://b:8080`

#### Scenario: Open value without a default
- **WHEN** `.env` has only `B_URL=http://${H}:8080/api` and the code requests `B_URL + "/x"` without a default
- **THEN** the host is unknown and the call matches by the path `/api/x`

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

### Requirement: Fields of settings classes read the deployed value
In Python a field of a class that extends pydantic's `BaseSettings` SHALL have the value that the deployment sets for its variable. The variable SHALL be `env_prefix` with the name of the field, or the names in `validation_alias`, `alias` or `env` of its `Field(..)`, compared without case. The default SHALL count only if the variable is not set. A variable that is set to an unknown value SHALL leave the field unknown. A loopback address SHALL count as not set, because it names no other service. A value of an example or test file, or one with an open variable, SHALL count as not set if the field has a default that is neither empty nor a loopback address. An argument of the constructor SHALL win over the deployed value. A prefix or an alias that is no literal SHALL leave the field to its default.

#### Scenario: Deployed value and default
- **WHEN** a `BaseSettings` class has `beta_url: str = "http://decoy"` and the deployment sets `BETA_URL` to `http://beta`
- **THEN** `settings.beta_url` is `http://beta`

#### Scenario: Prefix
- **WHEN** the class has `env_prefix="APP_"` and the deployment sets `APP_BETA_URL` and `BETA_URL`
- **THEN** `settings.beta_url` is the value of `APP_BETA_URL`

#### Scenario: Secret
- **WHEN** the deployment sets `BETA_URL` from a secret
- **THEN** `settings.beta_url` is unknown, also if the field has a default

#### Scenario: Sample settings of a developer
- **WHEN** the class has `aaa_url: str = "http://aaa"` and an env file sets `AAA_URL` to `http://localhost:10011`
- **THEN** `settings.aaa_url` is `http://aaa`

#### Scenario: Example file and a default
- **WHEN** the class has `beta_url: str = "http://beta"` and only `.env.example` sets `BETA_URL=http://decoy`
- **THEN** `settings.beta_url` is `http://beta`

#### Scenario: Shared settings
- **WHEN** two services import the same settings object from code outside of both, and their deployments set different values
- **THEN** each service reads its own value

#### Scenario: Plain model
- **WHEN** the class extends `BaseModel`
- **THEN** the field keeps its default

### Requirement: Library reads of the environment are lookups
In Python a call `env("X", default)`, or of `str`, `int`, `port` or `get_value` of `env`, SHALL be a lookup of `X` if `env` is an `Env()` of `environs` or `django-environ` that the file makes. The innermost scope that binds the name SHALL decide, and a second binding there SHALL make it no such object. In `with env.prefixed("APP_")` the variable SHALL be `APP_X`.

#### Scenario: Read with a type
- **WHEN** a file has `env = Env()` from `environs` and `BASE = env.str("BASE")`
- **THEN** `BASE` is the deployed value

#### Scenario: Another object called env
- **WHEN** `env` is a dictionary, a parameter or a function of the project
- **THEN** `env("X")` is no lookup

### Requirement: Objects made by a class method
In Python an object `C.load()` SHALL have the fields that the class method `load` passes in its only `return cls(..)`, by keyword or in a dictionary that nothing else in the method uses, if they are lookups or texts.

#### Scenario: Dictionary of lookups
- **WHEN** `load` has `config = {"queue": env("MY_QUEUE")}` and returns `cls(**config)`
- **THEN** `settings.queue` of `settings = C.load()` is the deployed value of `MY_QUEUE`

#### Scenario: Changed dictionary
- **WHEN** the method also runs `config["queue"] = other`
- **THEN** `settings.queue` is unknown

### Requirement: Local lookups without a deployment
Where no deployment was read, an environment lookup in a Python function SHALL have the default in the code, as one at module level does. An empty default and a loopback address SHALL be no value. Where a deployment was read, a lookup in code that belongs to no service SHALL stay unknown. This SHALL hold for message destinations too, also for a constant that is declared as a lookup.

#### Scenario: Default in a function
- **WHEN** `cli` runs without `--scrape` and a function has `base = os.getenv("B_URL", "http://beta")` and calls `requests.get(f"{base}/items")`
- **THEN** the target is `http://beta/items`

### Requirement: Defaults that are no literal
The default of a Python lookup SHALL be evaluated if it is no literal, as in `os.getenv("X") or DEFAULT`. A deployed value SHALL win over it.

#### Scenario: Constant as default
- **WHEN** no deployment sets `X` and the code has `DEFAULT = "http://beta:8080"` and `BASE = os.getenv("X") or DEFAULT`
- **THEN** `BASE` is `http://beta:8080`

#### Scenario: Deployed value
- **WHEN** the deployment sets `X` to `http://gamma:8080`
- **THEN** `BASE` is only `http://gamma:8080`
