## ADDED Requirements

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
