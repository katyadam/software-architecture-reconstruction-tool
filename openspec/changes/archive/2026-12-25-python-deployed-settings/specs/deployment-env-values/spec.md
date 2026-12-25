## ADDED Requirements

### Requirement: Fields of settings classes read the deployed value
In Python a field of a class that extends pydantic's `BaseSettings` SHALL have the value that the deployment sets for its variable. The variable SHALL be `env_prefix` with the name of the field, or the names in `validation_alias`, `alias` or `env` of its `Field(..)`, compared without case. The default SHALL count only if the variable is not set. A variable that is set to an unknown value SHALL leave the field unknown. A loopback address SHALL count as not set, because it names no other service. An argument of the constructor SHALL win over the deployed value. A prefix or an alias that is no literal SHALL leave the field to its default.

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
