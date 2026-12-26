use std::{collections::HashMap, rc::Rc};

use go_extractor::extraction::restcalls::evaluation::uri_generator::generate_target_uris as go_generate_target_uris;
use java_extractor::extraction::calls::helper_calls::{
    bind_call as java_bind_call, bind_helpers as java_bind_helpers,
};
use java_extractor::extraction::objects::Objects as JavaObjects;
use java_extractor::extraction::restcalls::evaluation::{
    uri_generator::generate_target_uris as java_generate_target_uris,
    url_sources::call_operands as java_call_operands,
};
use java_extractor::extraction::restcalls::identification::rest_template::open_method as java_open_method;
use models::{
    HttpMethod, ParsedCallable, RestCall,
    ir::{ast::Expr, language::Language, project::TypedFileRecord},
};
use python_extractor::extraction::message_edges::expressions as python_destinations;
use python_extractor::extraction::restcalls::evaluation::{
    helper_calls::{bind_call as python_bind_call, bind_helpers as python_bind_helpers},
    method_argument,
    object_index::Objects as PythonObjects,
    uri_generator as python_uris,
};
use statix::{
    env_lookup::{EnvLookup, EnvUse},
    go::matcher::GoCallableMatcher,
    java::matcher::JavaCallableMatcher,
    matcher::CallableMatcher,
    objects::FindObjects,
    python::{
        env_lookup::{env_lookup_in, mentions_env},
        matcher::PythonCallableMatcher,
    },
    symbolic::AnalysisResult,
};

/// Language-specific behaviour needed during Pass 3 REST-call evaluation.
///
/// Implement this trait to add support for a new language:
/// 1. Create a zero-sized struct for the language.
/// 2. Implement `matcher` and `generate_uris`.
/// 3. Add one arm to `backend_for`.
pub(crate) trait LanguageSpecificEvaluator {
    fn matcher(&self) -> Box<dyn CallableMatcher>;
    fn generate_uris(
        &self,
        template: &str,
        analysis: &AnalysisResult,
        enums: &HashMap<String, Vec<String>>,
    ) -> Vec<String>;
    /// The texts that the method of `call` can have, if it is an argument that is no literal.
    fn method_texts(
        &self,
        call: &RestCall,
        analysis: &AnalysisResult,
        enums: &HashMap<String, Vec<String>>,
    ) -> Vec<String>;
    /// The parts of the target of `call` that only the evaluator can read, by the text that
    /// `generate_uris` looks up. `file`: that of the call, one of `files`.
    fn call_operands(
        &self,
        call: &RestCall,
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
    ) -> Vec<(String, Expr)>;
    /// The source of the HTTP method of `call` if only its value tells it, and the method to take
    /// if that is not known.
    fn open_method<'c>(&self, call: &'c RestCall) -> Option<OpenMethod<'c>>;
    /// Does a call stay whose method is not known, if its host is?
    fn keeps_unknown_method(&self) -> bool;
    /// Methods of `file` with the calls of helpers bound to what they run, by hash, and those
    /// helpers. The keys in the values of `call_operands` name them too. `exact`: for the
    /// evaluation of values that have to be sure.
    fn bound_helpers(
        &self,
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
        exact: bool,
    ) -> Vec<(String, ParsedCallable)>;
    /// `source`, a call in the function with this name and hash, bound like `bound_helpers` does,
    /// and the helpers it runs. `None` if it runs no known one.
    fn bound_call(
        &self,
        source: &str,
        function: (&str, &str),
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
    ) -> Option<BoundCall>;
    /// Is `source`, a destination in `function` (name and hash) of `file`, made of other values, so
    /// that no name in it is the destination?
    fn is_composed(&self, source: &str, function: (&str, &str), file: &TypedFileRecord) -> bool;
    /// `source`, a destination that is an expression, bound like `bound_call` does.
    fn bound_destination(
        &self,
        source: &str,
        function: (&str, &str),
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
    ) -> Option<BoundCall>;
    /// Is the name of a variable without a value no destination? Else it stands for one.
    fn hides_unknown_names(&self) -> bool;
    /// `template` so that a name in it without a value stays a hole.
    fn with_holes(&self, template: &str) -> String;
    /// An expression of the source.
    fn parsed(&self, source: &str) -> Option<Expr>;
    /// Finds the objects in `files`; `None` if the language has no rule for them. `exact`: see
    /// `bound_helpers`.
    fn objects<'a>(&self, files: &'a [TypedFileRecord], exact: bool) -> Option<ObjectFinder<'a>>;
    /// Can `expression` be an environment lookup? A cheap test before `env_lookup`.
    fn mentions_env(&self, expression: &str) -> bool;
    /// The environment lookup an expression text stands for.
    fn env_lookup(&self, expression: &str) -> Option<EnvLookup>;
    /// The part of an expression text that gives its value, if not the whole.
    fn value_source(&self, expression: &str) -> Option<String>;
    /// `value_source`, if nothing is known about the other values of the expression.
    fn last_source(&self, expression: &str) -> Option<String>;
    /// Environment facts of a source text.
    fn env_use(&self, code: &str) -> EnvUse;
}

pub(crate) type OpenMethod<'c> = (&'c str, Option<HttpMethod>);
pub(crate) type BoundCall = (Expr, Vec<(String, ParsedCallable)>);

type MatcherFactory = fn() -> Box<dyn CallableMatcher>;
type CallOperands = fn(&RestCall, &TypedFileRecord, &[TypedFileRecord]) -> Vec<(String, Expr)>;
type BoundHelpers = fn(&TypedFileRecord, &[TypedFileRecord], bool) -> Vec<(String, ParsedCallable)>;
type BindCall = fn(&str, (&str, &str), &TypedFileRecord, &[TypedFileRecord]) -> Option<BoundCall>;
type IsComposed = fn(&str, (&str, &str), &TypedFileRecord) -> bool;
pub(crate) type ObjectFinder<'a> = Rc<dyn FindObjects<'a> + 'a>;
type MethodTexts = fn(&RestCall, &AnalysisResult, &HashMap<String, Vec<String>>) -> Vec<String>;
type UriGenerator = fn(&str, &AnalysisResult, &HashMap<String, Vec<String>>) -> Vec<String>;

struct EvaluatorStrategy {
    matcher_factory: MatcherFactory,
    uri_generator: UriGenerator,
    method_texts: MethodTexts,
    call_operands: CallOperands,
    open_method: fn(&RestCall) -> Option<OpenMethod<'_>>,
    keeps_unknown_method: bool,
    bound_helpers: BoundHelpers,
    bound_call: BindCall,
    is_composed: IsComposed,
    bound_destination: BindCall,
    hides_unknown_names: bool,
    with_holes: fn(&str) -> String,
    parsed: fn(&str) -> Option<Expr>,
    objects: for<'a> fn(&'a [TypedFileRecord], bool) -> Option<ObjectFinder<'a>>,
    mentions_env: fn(&str) -> bool,
    env_lookup: fn(&str) -> Option<EnvLookup>,
    value_source: fn(&str) -> Option<String>,
    last_source: fn(&str) -> Option<String>,
    env_use: fn(&str) -> EnvUse,
}

impl LanguageSpecificEvaluator for EvaluatorStrategy {
    fn matcher(&self) -> Box<dyn CallableMatcher> {
        (self.matcher_factory)()
    }

    fn generate_uris(
        &self,
        template: &str,
        analysis: &AnalysisResult,
        enums: &HashMap<String, Vec<String>>,
    ) -> Vec<String> {
        (self.uri_generator)(template, analysis, enums)
    }

    fn method_texts(
        &self,
        call: &RestCall,
        analysis: &AnalysisResult,
        enums: &HashMap<String, Vec<String>>,
    ) -> Vec<String> {
        (self.method_texts)(call, analysis, enums)
    }

    fn call_operands(
        &self,
        call: &RestCall,
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
    ) -> Vec<(String, Expr)> {
        (self.call_operands)(call, file, files)
    }

    fn open_method<'c>(&self, call: &'c RestCall) -> Option<OpenMethod<'c>> {
        (self.open_method)(call)
    }

    fn keeps_unknown_method(&self) -> bool {
        self.keeps_unknown_method
    }

    fn bound_helpers(
        &self,
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
        exact: bool,
    ) -> Vec<(String, ParsedCallable)> {
        (self.bound_helpers)(file, files, exact)
    }

    fn bound_call(
        &self,
        source: &str,
        function: (&str, &str),
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
    ) -> Option<BoundCall> {
        (self.bound_call)(source, function, file, files)
    }

    fn is_composed(&self, source: &str, function: (&str, &str), file: &TypedFileRecord) -> bool {
        (self.is_composed)(source, function, file)
    }

    fn bound_destination(
        &self,
        source: &str,
        function: (&str, &str),
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
    ) -> Option<BoundCall> {
        (self.bound_destination)(source, function, file, files)
    }

    fn hides_unknown_names(&self) -> bool {
        self.hides_unknown_names
    }

    fn with_holes(&self, template: &str) -> String {
        (self.with_holes)(template)
    }

    fn parsed(&self, source: &str) -> Option<Expr> {
        (self.parsed)(source)
    }

    fn objects<'a>(&self, files: &'a [TypedFileRecord], exact: bool) -> Option<ObjectFinder<'a>> {
        (self.objects)(files, exact)
    }

    fn mentions_env(&self, expression: &str) -> bool {
        (self.mentions_env)(expression)
    }

    fn env_lookup(&self, expression: &str) -> Option<EnvLookup> {
        (self.env_lookup)(expression)
    }

    fn value_source(&self, expression: &str) -> Option<String> {
        (self.value_source)(expression)
    }

    fn last_source(&self, expression: &str) -> Option<String> {
        (self.last_source)(expression)
    }

    fn env_use(&self, code: &str) -> EnvUse {
        (self.env_use)(code)
    }
}

static JAVA_EVALUATOR: EvaluatorStrategy = EvaluatorStrategy {
    matcher_factory: || Box::new(JavaCallableMatcher::new()),
    uri_generator: |template, analysis, _enums| java_generate_target_uris(template, analysis),
    method_texts: |_, _, _| vec![],
    call_operands: java_call_operands,
    open_method: java_open_method,
    keeps_unknown_method: false,
    // REST calls find their helpers by name and in `call_operands`.
    bound_helpers: |file, files, exact| match exact {
        true => java_bind_helpers(file, files),
        false => vec![],
    },
    bound_call: java_bind_call,
    is_composed: |_, _, _| false,
    bound_destination: java_bind_call,
    hides_unknown_names: false,
    // The generator writes them itself.
    with_holes: str::to_string,
    parsed: statix::java::parser::parse_expression,
    objects: |files, exact| Some(Rc::new(JavaObjects::new(files, exact))),
    mentions_env: |_| false,
    env_lookup: |_| None,
    value_source: |_| None,
    last_source: |_| None,
    env_use: |_| EnvUse::default(),
};

static PYTHON_EVALUATOR: EvaluatorStrategy = EvaluatorStrategy {
    matcher_factory: || Box::new(PythonCallableMatcher::new()),
    uri_generator: python_uris::generate_target_uris,
    method_texts: method_argument::method_texts,
    call_operands: python_uris::call_operands,
    open_method: |_| None,
    keeps_unknown_method: true,
    bound_helpers: python_bind_helpers,
    bound_call: |source, (_, hash), file, files| python_bind_call(source, hash, file, files),
    is_composed: python_destinations::is_composed,
    bound_destination: |source, (_, hash), file, files| {
        python_destinations::bind_destination(source, hash, file, files)
    },
    hides_unknown_names: true,
    with_holes: python_uris::with_holes,
    parsed: statix::python::parser::parse_expression,
    objects: |files, _| Some(Rc::new(PythonObjects::new(files))),
    mentions_env,
    env_lookup: env_lookup_in,
    value_source: python_extractor::extraction::message_edges::value_source,
    last_source: python_extractor::extraction::message_edges::last_source,
    env_use: python_extractor::extraction::container_env::env_use,
};

static GO_EVALUATOR: EvaluatorStrategy = EvaluatorStrategy {
    matcher_factory: || Box::new(GoCallableMatcher::new()),
    uri_generator: go_generate_target_uris,
    method_texts: |_, _, _| vec![],
    // The extractor already puts the text of helpers in the target.
    call_operands: |_, _, _| vec![],
    open_method: |_| None,
    keeps_unknown_method: false,
    bound_helpers: |_, _, _| vec![],
    bound_call: |_, _, _, _| None,
    is_composed: |_, _, _| false,
    bound_destination: |_, _, _, _| None,
    hides_unknown_names: false,
    with_holes: str::to_string,
    parsed: |_| None,
    objects: |_, _| None,
    // The extractor already reduces lookups to the bare name.
    mentions_env: |_| false,
    env_lookup: |_| None,
    value_source: |_| None,
    last_source: |_| None,
    env_use: |_| EnvUse::default(),
};

pub(crate) fn evaluation_for(language: Language) -> Option<&'static dyn LanguageSpecificEvaluator> {
    match language {
        Language::Java => Some(&JAVA_EVALUATOR),
        Language::Python => Some(&PYTHON_EVALUATOR),
        Language::Go => Some(&GO_EVALUATOR),
        Language::Unknown => None,
    }
}
