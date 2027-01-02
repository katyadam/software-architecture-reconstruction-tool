/// Matches the top-level `sap.ui.define(...)` / `sap.ui.require(...)` call.
/// Captures:
///   @callee    — the entire callee expression (e.g. `sap.ui.define`)
///   @arguments — the full `(arguments ...)` node containing array + factory fn
pub const AMD_DEFINE_QUERY: &str = "
(program
  (expression_statement
    (call_expression
      function: (_) @callee
      arguments: (arguments) @arguments)))
";

/// Matches methods declared inside a `.extend(\"ClassName\", { ... })` call.
/// Captures:
///   @extend_keyword — always \"extend\" (filtered by #eq? predicate)
///   @class_name     — the SAPUI5 fully-qualified class name string content
///   @method_name    — the property identifier key of the method pair
///   @method_body    — the value node (filtered in Rust for function_expression/arrow_function)
pub const CALLABLES_QUERY: &str = "
(call_expression
  function: (member_expression
    property: (property_identifier) @extend_keyword (#eq? @extend_keyword \"extend\"))
  arguments: (arguments
    (string (string_fragment) @class_name)
    (object
      (pair
        key: (property_identifier) @method_name
        value: (_) @method_body))))
";

/// Matches method call expressions of the form `receiver.methodName(args)`.
/// Captures:
///   @invoked_on — the receiver expression
///   @name       — the method name
///   @args       — the arguments node
pub const CALL_STATEMENTS_QUERY: &str = "
(call_expression
  function: (member_expression
    object: (_) @invoked_on
    property: (property_identifier) @name)
  arguments: (arguments) @args)
";
