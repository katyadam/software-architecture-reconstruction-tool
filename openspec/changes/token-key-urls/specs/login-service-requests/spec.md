# login-service-requests Specification

## ADDED Requirements

### Requirement: Settings that cause a request are calls
A setting to whose url a library sends a request for keys, user data or a token SHALL give a call of the service with that url and the method of the library: the key set, introspection, user info and token urls of Spring Security and of the older Spring OAuth, in each spelling that Spring takes, and `mp.jwt.verify.publickey.location`. An issuer SHALL give a `GET` of `<issuer>/.well-known/openid-configuration`, unless a key set url is set too. A url that only the browser of a user opens SHALL give no call. The call SHALL be matched like one in code.

#### Scenario: Key set from the environment
- **WHEN** `alpha` sets `spring.security.oauth2.resourceserver.jwt.jwk-set-uri=${JWKS_URL}`, its compose service has `JWKS_URL: http://beta:8080/.well-known/jwks.json`, and `beta` and `decoy` serve that path
- **THEN** `alpha` is linked to `beta` only

#### Scenario: Plain issuer name
- **WHEN** `issuer-uri` is `beta`
- **THEN** it gives no call

### Requirement: The host of such a url must be known
A url without `http` or `https`, or with a host that has no value, SHALL give no call. A variable SHALL have the value that the environment of the service sets, then the default in the setting, then that of an example file.

#### Scenario: Key file
- **WHEN** `mp.jwt.verify.publickey.location` is `classpath:keys/public.pem`
- **THEN** it gives no call

#### Scenario: Unknown variable
- **WHEN** the setting is `${JWKS_URL}` and nothing sets `JWKS_URL`
- **THEN** it gives no call

### Requirement: Shared settings count for services with the library
A setting in the file that a config server has for one service SHALL count for that service. One in the file for all services SHALL count for each service whose module, or a project module that it uses, names an `oauth2` library in its build file. Settings for tests SHALL NOT count.

#### Scenario: Service without security
- **WHEN** the config server has `security.oauth2.resource.user-info-uri` in `shared/application.yml` and the build file of `alpha` names no `oauth2` library
- **THEN** `alpha` gets no call

### Requirement: The key client of PyJWT is a call
`PyJWKClient(url)`, imported from `jwt`, SHALL give a `GET` of its url, also in module code.

#### Scenario: Module code
- **WHEN** a module has `jwks = jwt.PyJWKClient(os.environ["JWKS_URL"], lifespan=3600)` and the variable is `http://beta:8080/.well-known/jwks.json`
- **THEN** the service is linked to `beta`
