# Design

## Rule

Each file records its `@Bean` methods that return an HTTP client, and the qualifiers of the parameters and fields of such a type. An object that the framework makes gets, for each of them, the text that the only matching bean method returns: its base url.

## Decisions

- **Which bean.** Of the same type as written: by the qualifier, of these the primary one, else the only one, else by the name of the variable. Names are those in `@Bean`, else that of the method; `@Qualifier` on the method adds one. Any other annotation of a variable, like `@LoadBalanced`, stands for itself: the bean needs it too. More than one left: no base url, never a mix.
- **Which module.** That of the class, and the modules that its build file depends on, directly or not. Not that of another service.
- **What it returns.** The one `return` of the method, not that of a lambda in it. With several, the url is not known.
- **Fields.** Those with an annotation, or in the generated constructor of a class that the framework makes, if no method or constructor of the file sets them.
- **RestTemplate.** Its requests get the template `client + $ + path` of the other clients. A full url stays as it is.

## Limits

- `uri(b -> b.path("/a").build())` gives nothing, as before (`DELETE` with a path hole: any service).
- Fields of a superclass, setters, a client that a method returns (`client().get()`) or that `@PostConstruct` makes, a bean method that passes the client to a `new` object.
- A url from a properties object, `setUriTemplateHandler`, a qualifier whose constant is written in two ways: the path alone decides.
- `@Resource` without a name, a `return` in a `try`, a bean made from another client bean, an object that a `@Bean` method makes with `new`, a field whose name is also that of a local variable, a name like that of a secret (`tokenClient`): the path alone decides.
- Profiles and conditions are not read.

## Placement

- `java-extractor/src/extraction/objects/client_beans.rs`: beans, qualifiers, choice.
- `java-extractor/src/extraction/objects/constructors.rs`: gives them to parameters and fields.
- `java-extractor/src/extraction/properties/mod.rs`, `models/src/placeholders.rs`: the modules that a module uses.
- `statix/src/java/client_bases.rs`: `rootUri`.
- `java-extractor/src/extraction/restcalls/identification/rest_template.rs`: the template.
