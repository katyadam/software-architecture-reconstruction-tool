## ADDED Requirements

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
