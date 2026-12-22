# Spec Delta

## ADDED Requirements

### Requirement: Imported project files
`LanguageRules` SHALL give, for the files of its language and an index of all project files, edges from each file to the project files whose code it imports. The neutral default SHALL give none. The Go rules SHALL resolve an import path through the module path of the nearest `go.mod` above the importing file and give every project file directly in the imported package's directory. Imports outside the module SHALL give nothing.

#### Scenario: Go module-internal import
- **WHEN** `go-coffeeshop/go.mod` declares `module github.com/thangchung/go-coffeeshop` and `go-coffeeshop/cmd/counter/main.go` imports `github.com/thangchung/go-coffeeshop/internal/counter/app`
- **THEN** the imported files are the files directly in `go-coffeeshop/internal/counter/app`

#### Scenario: Go third-party import
- **WHEN** a Go file imports `google.golang.org/grpc`
- **THEN** that import gives no project files

#### Scenario: Neutral default
- **WHEN** a file of no supported language is given
- **THEN** it imports no project files through this rule
