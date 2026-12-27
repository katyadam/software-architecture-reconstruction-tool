## ADDED Requirements

### Requirement: Star imports of shared Python code
A service SHALL own the shared modules of the names that its files use from a star import, also if a package gives them with star imports of its own, and each module other than a package that it has a star import of. It SHALL NOT own a module only because the package also exports names of it.

#### Scenario: Facade
- **WHEN** `common/__init__.py` has star imports of `api` and `bill`, and a file of `alpha` has `from common import *` and uses a name of `api` only
- **THEN** `alpha` owns `common/api.py` and not `common/bill.py`
