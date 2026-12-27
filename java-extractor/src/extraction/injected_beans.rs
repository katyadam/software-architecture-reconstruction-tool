//! The class behind an interface that the framework injects: no import leads to it.

use std::collections::HashMap;

use models::ir::language_rules::ImportEdge;
use models::ir::project::TypedFileRecord;
use models::{Assignment, Scope};

use crate::extraction::calls::targets::{Type, declared, is_same_type, last_part};
use crate::extraction::type_imports::{TypeIndex, by_type, resolve};
use crate::parsing::parameters::parse_callable_params;

/// Starts of the annotations with which the configuration can leave out a bean.
const OPTIONAL: &[&str] = &[
    "Conditional",
    "Profile",
    "Alternative",
    "IfBuild",
    "UnlessBuild",
];

/// Annotations of interfaces that the framework implements itself.
const PROXIED: &[&str] = &["FeignClient", "RegisterRestClient"];

/// Each file with a bean that gets another one through a supertype -> the file of that one, if it
/// is the only class that it can be.
pub fn bean_edges(files: &[&TypedFileRecord]) -> Vec<ImportEdge> {
    let beans = Beans::new(files);
    let mut edges = Vec::new();
    for file in files {
        let managed = &file.declared_types.managed;
        for (key, field) in &file.assignments {
            let Scope::Class(class) = &key.scope else {
                continue;
            };
            let is_injected = field.value.is_empty()
                && managed.iter().any(|path| last_part(path) == class.as_str())
                && !sets_itself(file, field);
            if is_injected
                && let Some((declaring, path)) = resolve(&field.variable_type, file, &beans.index)
                && let Some((bean, _)) = beans.only_one(declaring, &path)
            {
                edges.push((file.file_path.clone(), bean.file_path.clone()));
            }
        }
    }
    edges
}

/// Does a constructor or method give `field` something else than what it gets as a parameter?
fn sets_itself(file: &TypedFileRecord, field: &Assignment) -> bool {
    let name = &field.variable_name;
    file.assignments.iter().any(|(key, set)| {
        let Scope::Function(header) = &key.scope else {
            return false;
        };
        let mut words = set.value.split(|c: char| !c.is_alphanumeric() && c != '_');
        let parameters = parse_callable_params(&header[header.find('(').unwrap_or(0)..]);
        let is_passed = |word| {
            let mut same = parameters.iter().filter(|p| p.name == word);
            same.any(|p| p.datatype.as_ref() == Some(&field.variable_type))
        };
        (key.variable_name == *name || key.variable_name.strip_prefix("this.") == Some(name))
            && !set.value.is_empty()
            && !words.any(is_passed)
    })
}

struct Beans<'a> {
    files: Vec<&'a TypedFileRecord>,
    index: TypeIndex<'a>,
    /// File and path of a type -> the types that extend or implement it.
    derived: HashMap<(&'a str, String), Vec<Type<'a>>>,
}

impl<'a> Beans<'a> {
    /// Without those of tests.
    fn new(files: &[&'a TypedFileRecord]) -> Self {
        let running = files.iter().copied();
        let running = running.filter(|f| !f.language.is_test_path(&f.file_path));
        let files: Vec<_> = running.collect();
        let index = by_type(&files);
        let mut derived: HashMap<_, Vec<Type>> = HashMap::new();
        for file in &files {
            for (path, above) in &file.declared_types.supertypes {
                for (declaring, parent) in above.iter().filter_map(|n| resolve(n, file, &index)) {
                    let types = derived.entry((declaring.file_path.as_str(), parent));
                    types.or_default().push((*file, path));
                }
            }
        }
        Self {
            files,
            index,
            derived,
        }
    }

    /// The only bean below the type `path` of `file`. `None` if another class, a method or a
    /// setting can decide which object it is.
    fn only_one(&self, file: &'a TypedFileRecord, path: &str) -> Option<Type<'a>> {
        let below = |(file, path): Type<'a>| {
            let key = (file.file_path.as_str(), path.to_string());
            self.derived.get(&key).map_or(&[][..], Vec::as_slice)
        };
        let is_bean = |(file, path): &Type| file.declared_types.managed.contains(*path);
        let mut types = vec![(file, declared(file, path)?)];
        let mut next = 0;
        while let Some(class) = types.get(next).copied() {
            next += 1;
            for class in below(class) {
                if !types.iter().any(|known| is_same_type(*known, *class)) {
                    types.push(*class);
                }
            }
        }
        // A class that is no bean itself can still be made by hand, a base class is not.
        let mut found = types.iter().filter(|t| is_bean(t) || below(**t).is_empty());
        let bean = found.next().filter(|_| found.next().is_none())?;
        let is_sure = is_bean(bean) && !self.names(bean.0, OPTIONAL);
        let is_other =
            |(file, path): &Type| self.names(file, PROXIED) || self.is_returned(last_part(path));
        (is_sure && !types.iter().any(is_other)).then_some(*bean)
    }

    /// Does a method, like one with `@Bean`, give an object of `class`?
    fn is_returned(&self, class: &str) -> bool {
        let mut methods = self.files.iter().flat_map(|f| &f.callables);
        methods.any(|m| {
            let header = m.metadata.name.split(['(', '<']).next().unwrap_or_default();
            let returned = header.split_whitespace().next().unwrap_or_default();
            !m.metadata.is_constructor && last_part(returned) == class
        })
    }

    /// Does `file` name one of these annotations, and no project type of that name?
    fn names(&self, file: &TypedFileRecord, annotations: &[&str]) -> bool {
        let mut names = file.declared_types.mentioned.iter().map(|n| last_part(n));
        names.any(|name| {
            annotations.iter().any(|a| name.starts_with(a))
                && resolve(name, file, &self.index).is_none()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::extract_syntactic;

    const USER: &str = "@Service class User { private final Client client; }";
    const IMPL: &str = "@Component class Impl implements Client { }";

    /// The files, named after their types, that the bean `User` leads to.
    fn beans(codes: &[(&str, &str)]) -> Vec<String> {
        let client = ("Client", "interface Client { }");
        let records = codes.iter().chain([&client]).map(|(name, code)| {
            let code = format!("package p;\n{code}");
            extract_syntactic(&code, &format!("{name}.java"))
                .unwrap()
                .into()
        });
        let records: Vec<TypedFileRecord> = records.collect();
        let edges = bean_edges(&records.iter().collect::<Vec<_>>()).into_iter();
        let edges = edges.filter(|(from, _)| from == "User.java");
        edges.map(|(_, to)| to.replace(".java", "")).collect()
    }

    #[test]
    fn the_only_bean_counts() {
        let profile = "@Component class Impl implements Client { Profile p; }";
        let base = ("Base", "abstract class Base implements Client { }");
        let below = ("Impl", "@Component class Impl extends Base { }");
        let test = (
            "src/test/java/Fake",
            "@Component class Fake implements Client { }",
        );
        let own = ("User", USER);
        assert_eq!(beans(&[own, ("Impl", IMPL)]), ["Impl"]);
        assert_eq!(beans(&[own, base, below]), ["Impl"]);
        let domain = ("Profile", "class Profile { }");
        assert_eq!(beans(&[own, ("Impl", profile), domain]), ["Impl"]);
        let user = "@Service class User { Client client; User(Client c) { this.client = c; } }";
        assert_eq!(beans(&[("User", user), ("Impl", IMPL)]), ["Impl"]);
        assert_eq!(beans(&[own, ("Impl", IMPL), test]), ["Impl"]);
    }

    #[test]
    fn no_guess_without_a_unique_bean() {
        for (name, code) in [
            ("Other", "@Component class Other implements Client { }"),
            ("Other", "class Other implements Client { }"),
            (
                "Config",
                "class Config { @Bean Client client() { return null; } }",
            ),
        ] {
            assert!(
                beans(&[("User", USER), ("Impl", IMPL), (name, code)]).is_empty(),
                "{code}"
            );
        }
        for code in [
            "class Impl implements Client { }",
            "@Profile(\"x\") @Component class Impl implements Client { }",
            "@ConditionalOnProperty(\"x\") @Component class Impl implements Client { }",
        ] {
            assert!(
                beans(&[("User", USER), ("Impl", code)]).is_empty(),
                "{code}"
            );
        }
        for user in [
            "class User { private final Client client; }",
            "@Service class User { private Client client = new Client() { }; }",
            "@Service class User { void go(Client client) { } }",
            "@Service class User { Client client; User(Maker m) { this.client = m.make(); } }",
            "@Service class User implements Client { }",
        ] {
            assert!(
                beans(&[("User", user), ("Impl", IMPL)]).is_empty(),
                "{user}"
            );
        }
    }
}
