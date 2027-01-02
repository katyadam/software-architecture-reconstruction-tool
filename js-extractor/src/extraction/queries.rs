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
