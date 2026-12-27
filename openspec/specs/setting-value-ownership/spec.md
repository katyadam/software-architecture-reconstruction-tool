# setting-value-ownership Specification

## Purpose
Defines which of several same-named setting values a source file reads, so that services do not read each other's values and results repeat between runs.

## Requirements

### Requirement: Scraped env values belong to a service
The extractor SHALL resolve a scraped env name for a source file to the value of the nearest owner whose directory contains the file. A dotenv file SHALL own its directory. A compose service block SHALL own its build context, or the directory below that context named like the service if there is one. An image-only block SHALL own only the directory below the compose file named like the service. That directory SHALL NOT lie inside the directory of a configured service. That limit SHALL NOT apply to a block whose build context is not known, such as `${DIR}/db`. A match by service name SHALL NOT outrank an env file in the service's own directory. A dotenv file elsewhere in the directory of a configured service SHALL also belong to the files of that service, below the owners from the file up to the service directory and above those outside it; for a settings field the one that shares more directories with the file SHALL come first, and a prefixed name SHALL count only if no owner has the exact one; for an environment variable every file of the service SHALL read the same one. It SHALL NOT belong to files of a service nested in or around that service, and SHALL NOT count if it is an example file or for tests (`test` or `tests` as a word of a directory or file name), or for a value with an open variable. A compose block SHALL rank above it if it names the service directory and no other configured service has that name. Without an owner the merged project-wide value SHALL be used.

#### Scenario: Two services define the same name
- **WHEN** `alpha/sample.env` sets `CDS_URL=http://cds-a:1`, `beta/sample.env` sets `CDS_URL=http://cds-b:2`, and both services call `settings.cds_url`
- **THEN** each call resolves to the value of its own service on every run

#### Scenario: One compose file for two services
- **WHEN** a root compose file sets `CDS_URL` to different values for service `alpha` and for a service built from `./beta`
- **THEN** files under `alpha/` and `beta/` each read their own block

#### Scenario: Prefixed own name against a foreign exact name
- **WHEN** `alpha/.env` sets `CDS_URL` and `beta/sample.env` sets `ZETA_CDS_URL`
- **THEN** the field `cds_url` in `beta` takes the value of `ZETA_CDS_URL`

#### Scenario: User constant
- **WHEN** the constants file sets a name that is also scraped
- **THEN** every file reads the value from the constants file

#### Scenario: Env file beside the sources
- **WHEN** `z/config/.env` sets `B_URL=http://b:8000`, `c/.env` sets `B_URL=http://c:8000`, and `z/src/m.py` of the service `z` calls `settings.b_url`
- **THEN** the call goes to `http://b:8000`

#### Scenario: Service directory first
- **WHEN** `z/.env` and `z/config/.env` set the same name
- **THEN** files under `z/src/` read the value of `z/.env`

#### Scenario: Nested service
- **WHEN** services lie in `z` and `z/in`, and `z/config/.env` and `z/in/config/.env` set the same name
- **THEN** each service reads its own file

#### Scenario: Outside every service
- **WHEN** `tools/config/.env` sets a name and no service lies in `tools`
- **THEN** it does not belong to `tools/src/m.py`

#### Scenario: Values for tests
- **WHEN** only `z/tests/.env` sets `B_URL` and `z/src/m.py` reads it with a default
- **THEN** the default stays

#### Scenario: Folder with the name of a compose service
- **WHEN** `z/docker-compose.yml` sets `B_URL` for the image-only service `db`, `z/.env` sets it too, and `z/src/db/m.py` of the service `z` reads it
- **THEN** it reads the value of `z/.env`

#### Scenario: Build context inside a service
- **WHEN** the compose service `db` has the build context `z/src/db`
- **THEN** `z/src/db/m.py` reads the value of that block

### Requirement: Imports resolve to the nearest module
When an imported module path matches several project files by whole trailing path components, the extractor SHALL choose the file that shares the most leading directories with the importer, then the lowest path.

#### Scenario: Same module path in two services
- **WHEN** `alpha/app/settings.py` and `beta/app/settings.py` exist and `beta/app/client.py` imports `app.settings`
- **THEN** the import resolves to `beta/app/settings.py` on every run

### Requirement: Own constants win
A constant declared in a file SHALL take precedence in that file over a same-named constant of another file, also when it is declared in a class. When one file declares a name several times, the module-level value SHALL win, then the value of the first class by name.

#### Scenario: Same class constant in two services
- **WHEN** a class in `alpha` and a class in `beta` both declare `BASE` with different values and use it as a call host
- **THEN** each call uses the value of its own file

#### Scenario: Module level and class level
- **WHEN** one file declares `TOPIC = "a"` at module level and `TOPIC = "b"` in a class
- **THEN** the project constant `TOPIC` is `"a"` on every run

### Requirement: Repeatable output order
The extractor SHALL write services, connections and context map links in sorted order.

#### Scenario: Repeated runs
- **WHEN** the same project is analysed several times with the same options
- **THEN** `sdg.json` and `context_map.json` are byte-identical

### Requirement: Go names resolve in their package
A Go name that a file does not declare SHALL take the value of the constant or variable of that name in the file's own package, and a name qualified by an import SHALL take it from the imported project package, whatever the case of the name. It SHALL NOT take the value of a same-named constant of another package. A name with several different values, and a variable that non-test code assigns after its declaration, SHALL stay unknown. A parameter or local variable SHALL hide a constant of another file.

#### Scenario: Constant of another file
- **WHEN** `a/main.go` calls `http.Get(baseURL + "/x")`, `a/conf.go` in the same package declares `baseURL = "http://b"`, and a package that sorts earlier declares another `baseURL`
- **THEN** the call goes to `http://b/x`

#### Scenario: Not declared in the package
- **WHEN** only another package declares `BASE_URL`
- **THEN** the host of the call stays unknown

#### Scenario: Imported package
- **WHEN** a file imports `x.y/a/conf` and uses `conf.BaseURL`
- **THEN** it takes the value declared in the directory of that package

#### Scenario: Test files
- **WHEN** only `a_test.go` declares `baseURL`
- **THEN** other files of the directory do not see it

### Requirement: Python attributes of an imported module
In Python a constant that is read as an attribute of an imported project module SHALL have the value that it has at the end of that module, in REST targets, message destinations and module-level values. This SHALL hold for `import pkg.mod`, `import pkg.mod as m`, `from pkg import mod` and relative forms. The module SHALL be looked up from the directories around the importer, and SHALL NOT be a same-named module of another service. The attribute SHALL stay unknown if the module does not assign it exactly once and to a known value, if a later `import *` can replace it, if the imports of that name in the file lead to different modules, if the name stands for an object in a module, or if other code of the file binds the name.

#### Scenario: Forms of the import
- **WHEN** `shop/settings.py` has `BETA_URL = "http://beta"` and a file requests `settings.BETA_URL + "/items"` after `from shop import settings`
- **THEN** the target is `http://beta/items`

#### Scenario: Same module name in two services
- **WHEN** two services have a module `shop.settings` with different values of `BETA_URL`, or only the other one declares it
- **THEN** each service reads its own value, and the one without it has none

#### Scenario: Parameter with the name of the module
- **WHEN** the function that sends the request has a parameter `settings`
- **THEN** the target keeps the hole `{settings.BETA_URL}`

### Requirement: Django settings are the module that the project names
`settings` imported from `django.conf` SHALL stand for the module that `DJANGO_SETTINGS_MODULE` names: the value that the deployment sets for the file, else the literal that a file passes to `os.environ.setdefault`. Such a default SHALL count for the files below the directory that the named module starts in, and the nearest directory SHALL win. It SHALL be unknown if defaults for that directory name different modules, one of them is not in the project or is no literal, or if the deployment sets it to an unknown value.

#### Scenario: Default in manage.py
- **WHEN** `alpha/manage.py` sets the default `shop.settings`, and `alpha/shop/settings.py` has `BETA_URL = "http://beta"`
- **THEN** `settings.BETA_URL` is `http://beta` in every file below `alpha`

#### Scenario: Two defaults
- **WHEN** `manage.py` names `shop.dev`, `shop/wsgi.py` names `shop.prod`, and no deployment is known
- **THEN** `settings.BETA_URL` stays unknown

#### Scenario: Deployed module
- **WHEN** compose sets `DJANGO_SETTINGS_MODULE: shop.prod` for the service
- **THEN** `settings.BETA_URL` has the value of `shop/prod.py`
