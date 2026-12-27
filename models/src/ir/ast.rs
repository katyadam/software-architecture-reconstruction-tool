use crate::source_code::SourceSpan;

// TODO: Add more valuetypes - Boolean, Number,... - Now Python takes "true" as correct boolean and Java takes "True" as correct boolean - both are wrong
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Expr {
    Literal(String),
    Var(String),
    Concat(Box<Expr>, Box<Expr>),
    StructLiteral {
        type_name: Option<String>,
        fields: Vec<(String, Expr)>,
    },
    Call {
        name: String,
        receiver: Option<Box<Expr>>,
        args: Vec<Expr>,
    },
    #[default]
    Empty,
    Joined {
        vals: Vec<Expr>,
    },
    /// Attribute access: `object.field` (e.g. `settings.as_url`).
    Attr {
        object: Box<Expr>,
        field: String,
    },
}

/// A reference from an outer callable to a nested callable defined in its body.
/// Used to propagate outer-scope variables (captured closure env) into the inner
/// callable during symbolic evaluation.
#[derive(Clone, Debug, PartialEq)]
pub struct NestedRef {
    /// Mangled key of the inner callable in the callables map.
    pub key: String,
    /// SHA-256 hex hash of the inner function's full text.
    /// Matches `RestCall::function_hash` so captured scopes can be looked up
    /// by hash rather than mangled name, avoiding key collisions between sibling
    /// inner functions that share a name but have different bodies.
    pub hash: String,
    /// First byte of the inner function in the file.
    pub start: u32,
    /// Names of variables from the outer scope that the inner callable reads.
    pub captured: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    Declaration {
        name: String,
        dtype: Option<String>,
        value: Expr,
    },
    Assignment {
        name: String,
        value: Expr,
    },
    If {
        condition: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Option<Vec<Stmt>>,
    },
    TryCatch {
        try_branch: Vec<Stmt>,
        catch_branch: Vec<Stmt>,
    },
    Return(Expr),
    /// Marks where the statements after it come from, up to the next marker.
    Site {
        span: SourceSpan,
        kind: SiteKind,
    },
    /// Code that is not read binds this name.
    Unread(String),
    /// A run of the loop before can have made this assignment, which also stands in the body.
    /// `x = x`: it can have made another one, whose value is not known.
    Replay {
        name: String,
        value: Expr,
    },
    /// `break` or `continue`.
    Leave,
    /// `throw` or `raise`.
    Raise,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteKind {
    Statement,
    /// First in the code of a lambda: that code runs at an unknown later time.
    Later,
    /// First in a `finally`: it also runs after a `return` in the `try`.
    Finally,
    /// First in the body of a loop: control comes behind it also from a `break`.
    Loop,
    /// First in the `else` of a `try`: its handlers do not handle errors from there on.
    Else,
    /// First in a block of a module that may change its constants: only calls of the module read it.
    ForCalls,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallableAst {
    pub statements: Vec<Stmt>,
    /// Nested callables defined inside this callable's body.
    pub nested: Vec<NestedRef>,
    /// First byte of the callable in the file: the spans in `statements` count from there on
    /// in every callable with the same text.
    pub start: u32,
}
