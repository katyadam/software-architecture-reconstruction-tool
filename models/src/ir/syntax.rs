use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::{
    Assignment, AssignmentKey, Endpoint, Entity, Import, MessageEdge, ParsedCallStatement,
    ParsedCallable, RestCall, RouteFact,
    enums::EnumDefinition,
    ir::{language::Language, project::Sited},
    source_code::SourceSpan,
};

/// Pass 1 output: one per source file.
///
/// Carries syntax, plus REST calls and message edges that only the syntax
/// tree can reveal (annotation-declared clients). Call-based ones are
/// identified in Pass 2, once types are resolved, and live on `TypedFileRecord`.
pub struct FileRecord {
    pub file_path: String,
    pub language: Language,

    // Raw code elements (syntax-level, per-file)
    pub imports: Vec<Import>,
    pub entities: Vec<Entity>, // Fields have raw datatype, no datatype_signature yet
    pub endpoints: Vec<Endpoint>, // URI may be incomplete (no prefix chaining)
    pub callables: Vec<ParsedCallable>,
    pub call_statements: Vec<ParsedCallStatement>, // Argument.datatype = "any" (unresolved)
    pub assignments: HashMap<AssignmentKey, Assignment>,

    // Identified enums (Python: from entities, Java: from enum declarations)
    pub enums: Vec<EnumDefinition>,

    // Java message extraction currently includes annotation- and interface-based
    // candidates that require the source tree and therefore remain Pass 1 data.
    pub raw_message_edges: Vec<Sited<MessageEdge>>,

    // Pass 2 identifies them.
    pub raw_restcalls: Vec<Sited<RestCall>>,

    /// Router composition only the syntax tree can reveal (Java annotations);
    /// Pass 2 adds what the adapters derive from the other elements.
    pub route_facts: Vec<RouteFact>,
    pub declared_types: DeclaredTypes,
}

/// Named types of a file with their constants; empty for languages that need no such scoping.
#[derive(Debug, Default)]
pub struct DeclaredTypes {
    pub package: String,
    /// Dotted type path (`Outer.Inner`) -> constant -> value as source text.
    /// Go: struct -> field -> its type, and the same for package variables under `""`.
    pub constants: BTreeMap<String, BTreeMap<String, String>>,
    /// Dotted type path -> types it extends or implements, as written. Java only.
    pub supertypes: BTreeMap<String, Vec<String>>,
    /// Go: type -> its embedded types and the methods of an interface, as written.
    pub members: BTreeMap<String, Vec<String>>,
    /// Simple names in the file that can denote a type, declared here or not. Go: only
    /// declared ones. Python: only the names that a file with a star import uses.
    pub mentioned: BTreeSet<String>,
    /// Go: variables the file assigns or takes the address of, as written.
    /// Java: fields declared here (`Outer.field`) whose declaration does not give their value,
    /// and the bare name of each field of another object or type that the file assigns.
    /// Python: only those bare names, `global x` for a module variable that a function binds, and
    /// `module x` for a class or an import of the module itself.
    pub assigned: BTreeSet<String>,
    /// Fields declared here (`Outer.field`) that other files can assign. Java only.
    pub exposed: BTreeSet<String>,
    /// Fields declared here (`Outer.field`) that something else than a constructor can set. Java.
    /// Go: those of `assigned` that are no variable of the function that assigns them.
    pub reset: BTreeSet<String>,
    /// Dotted type path -> the fields that each constructor sets that the code does not show, in
    /// the order of its parameters. Java only.
    pub generated_constructors: BTreeMap<String, Vec<Vec<String>>>,
    /// Dotted paths of the types that the framework makes an object of. Java only.
    pub managed: BTreeSet<String>,
    /// Fields declared here (`Outer.field`) that not every subclass inherits: `true` for private
    /// ones, `false` for those only the package sees. Java only.
    pub uninherited: BTreeMap<String, bool>,
    /// Method hash or dotted type path -> types of the anonymous classes directly around it,
    /// up to the next named type. Java only.
    pub anonymous: BTreeMap<String, Vec<String>>,
    /// Method hash -> names in the method that are no fields of its class. Java only.
    pub bound: BTreeMap<String, BTreeSet<String>>,
    /// Dotted type path or method hash -> field or parameter that gets the value of a setting.
    /// Java only, until the settings are bound.
    pub settings: BTreeMap<String, BTreeMap<String, Setting>>,
    /// The Spring HTTP clients, queues and exchanges that `@Bean` methods make. Java only.
    pub client_beans: Vec<ClientBean>,
    /// Dotted type path or method hash -> annotated field or parameter for such a bean -> its
    /// qualifiers.
    pub qualifiers: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// Dotted path of each JAX-RS application -> its path. Java only.
    pub applications: BTreeMap<String, Application>,
    /// Dotted path of each interface -> its request mappings. Java only.
    pub mapped_interfaces: BTreeMap<String, MappedInterface>,
    /// The objects that the file sends with a RabbitMQ client. Java only.
    pub sent: Vec<SentObject>,
    /// Python only.
    pub classes: BTreeMap<String, DeclaredClass>,
    /// Text of the file, until it is extracted again with the constants of its package. Go only.
    pub source: String,
    /// gRPC services that a `.proto` file, or generated code that is not extracted, defines.
    pub grpc_services: Vec<GrpcService>,
    /// Go only.
    pub url_words: UrlWords,
    /// First and last byte of each call like `c.http.Get(url)` whose receiver is an HTTP client by
    /// its type. Go only.
    pub client_calls: BTreeSet<(u32, u32)>,
    /// Unexported function or method -> the unexported names in it, `""` for all other code and
    /// `//` for the names in directives. Go only.
    pub uses: HashMap<String, HashSet<String>>,
    /// Names of the functions whose calls here cannot run and are left out. Go only.
    pub dropped_calls: HashSet<String>,
}

/// What a file says about the words of a URL: does `items` in one come from a string?
#[derive(Debug, Default)]
pub struct UrlWords {
    /// Identifiers.
    pub names: HashSet<String>,
    /// Environment variables that are read: the text of a lookup is the name.
    pub variables: HashSet<String>,
    /// Words of string literals up to a verb: `api` and `/item-` of `"api/item-%s"`.
    pub literals: HashSet<String>,
}

/// A method with `@Bean` that makes an HTTP client, a queue or an exchange.
#[derive(Debug)]
pub struct ClientBean {
    /// As written.
    pub class: String,
    /// Also its annotations.
    pub names: Vec<String>,
    /// Hash of the method, unless it returns at several places.
    pub method: Option<String>,
    /// Root directories of the modules that can get it.
    pub users: BTreeSet<String>,
}

/// A class with `@ApplicationPath`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Application {
    /// Source text of the path.
    pub path: String,
    /// The types that its body names, as written.
    pub mentioned: BTreeSet<String>,
    /// Does its body have a class literal, `Items.class`?
    pub has_class_literal: bool,
}

/// What an interface says about HTTP requests, as source text.
#[derive(Debug, Clone)]
pub struct MappedInterface {
    /// Scheme and host, only for a client.
    pub host: Option<String>,
    /// The configuration key of a MicroProfile client, empty if it names none.
    pub config_key: Option<String>,
    pub prefix: Option<String>,
    pub methods: Vec<MappedMethod>,
    /// The `extends` clause.
    pub extends: String,
    pub span: SourceSpan,
}

#[derive(Debug, Clone)]
pub struct MappedMethod {
    /// The name and the simple types of the parameters. A type variable has an empty name: `[]`.
    pub signature: Vec<String>,
    /// One per HTTP method and path. The target is only the path of the method.
    pub requests: Vec<RestCall>,
}

/// A variable that the framework fills from the configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    /// With its placeholders: `http://${host}:${port:80}`.
    pub text: String,
    /// Is it a text or a number that nothing else sets?
    pub is_fixed: bool,
}

/// An object that a function gives to a messaging client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentObject {
    /// Its type as written.
    pub class: String,
    /// Hash of the function and index of its parameter, if only the callers know the type.
    pub parameter: Option<(String, usize)>,
    /// Does the function ask for the class of an object, as for a queue named after it?
    pub reads_class: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrpcService {
    /// With the proto package, as on the wire: `shop.orders.v1.OrdersService`.
    pub full_name: String,
    /// The `*_package` options of the `.proto` file (`java_package`, ..): where the
    /// generated code of a language lies.
    pub language_packages: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct DeclaredClass {
    /// As written.
    pub bases: Vec<String>,
    /// Name -> hash of each definition in the body of the class, empty for one that is no plain
    /// method.
    pub methods: BTreeMap<String, Vec<String>>,
    /// Name -> hash of the method that a read of the attribute runs, `@property`. Empty if that
    /// does not tell the value.
    pub properties: BTreeMap<String, String>,
    /// The methods and properties that only a subclass gives a value, and whether the code says so:
    /// an empty body can also be the whole method.
    pub abstract_methods: BTreeMap<String, bool>,
    /// The properties, and the methods called on `self`, of the class and its bases that a
    /// subclass of one of them replaces. Known from Pass 2 on.
    pub replaced: BTreeSet<String>,
    /// Is it a base of a class outside of tests? Known from Pass 2 on.
    pub is_extended: bool,
    /// The variables that the body of the class sets, in that order, with the source of the
    /// value, empty for one that is not a plain assignment.
    pub variables: Vec<(String, String)>,
    /// Attributes that a method sets in a way that its statements do not show, like
    /// `self.x += 1` or `cls.x = 1`.
    pub unread: BTreeSet<String>,
    /// Method that makes an object -> fields that the object reads from the environment then.
    pub environment: BTreeMap<String, Vec<EnvField>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvField {
    pub name: String,
    /// The variables that give the value, the first one that is set.
    pub variables: Vec<String>,
    /// Source of the value without them.
    pub default: Option<String>,
}

impl DeclaredClass {
    pub fn has_method(&self, hash: &str) -> bool {
        self.methods.values().flatten().any(|h| h == hash)
    }
}

impl DeclaredTypes {
    /// Path of the only type here that declares the constant `name`.
    pub fn declaring(&self, name: &str) -> Option<&str> {
        let mut types = self.constants.iter().filter(|(_, c)| c.contains_key(name));
        let (path, _) = types.next()?;
        types.next().is_none().then_some(path.as_str())
    }

    /// Path here of the type `qualified` (`com.x.Outer.Inner` -> `Outer.Inner`), if declared.
    pub fn path_of<'n>(&self, qualified: &'n str) -> Option<&'n str> {
        let path = match self.package.as_str() {
            "" => qualified,
            package => qualified.strip_prefix(package)?.strip_prefix('.')?,
        };
        self.constants.contains_key(path).then_some(path)
    }
}

pub struct SyntacticIR {
    pub file_records: Vec<FileRecord>,
}
