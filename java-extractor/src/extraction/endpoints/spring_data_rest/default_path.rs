//! Path of a repository without a configured one: the plural of its domain class.

/// Ending of the lower-case name, letters to cut, letters to add. The first match counts.
// ponytail: the common part of Evo Inflector, which Spring uses; add its rare word lists if a
// project needs them.
const PLURALS: &[(&str, usize, &str)] = &[
    ("fish", 0, ""),
    ("sheep", 0, ""),
    ("deer", 0, ""),
    ("series", 0, ""),
    ("species", 0, ""),
    ("news", 0, ""),
    ("homework", 0, ""),
    ("child", 0, "ren"),
    ("quiz", 0, "zes"),
    ("money", 0, "s"),
    ("human", 0, "s"),
    ("man", 2, "en"),
    ("mouse", 4, "ice"),
    ("tooth", 4, "eeth"),
    ("foot", 3, "eet"),
    ("cis", 2, "es"),
    ("sis", 2, "es"),
    ("xis", 2, "es"),
    ("datum", 2, "a"),
    ("criterion", 2, "a"),
    ("persona", 0, "e"),
    ("ch", 0, "es"),
    ("sh", 0, "es"),
    ("s", 0, "es"),
    ("x", 0, "es"),
    ("z", 0, "es"),
    ("alf", 1, "ves"),
    ("elf", 1, "ves"),
    ("olf", 1, "ves"),
    ("leaf", 1, "ves"),
    ("arf", 1, "ves"),
    ("nife", 2, "ves"),
    ("life", 2, "ves"),
    ("wife", 2, "ves"),
    ("ay", 0, "s"),
    ("ey", 0, "s"),
    ("oy", 0, "s"),
    ("uy", 0, "s"),
    ("y", 1, "ies"),
    ("photo", 0, "s"),
    ("todo", 0, "s"),
    ("auto", 0, "s"),
    ("macro", 0, "s"),
    ("casino", 0, "s"),
    ("ao", 0, "s"),
    ("eo", 0, "s"),
    ("io", 0, "s"),
    ("oo", 0, "s"),
    ("uo", 0, "s"),
    ("o", 0, "es"),
];

/// `OrderItem` -> `orderItems`.
pub(super) fn default_path(domain_class: &str) -> String {
    let mut chars = domain_class.chars();
    let first = chars.next().map(|c| c.to_ascii_lowercase());
    let name: String = first.into_iter().chain(chars).collect();
    let lower = name.to_ascii_lowercase();
    let rule = PLURALS.iter().find(|(end, ..)| lower.ends_with(end));
    let (_, cut, add) = rule.unwrap_or(&("", 0, "s"));
    format!("{}{add}", &name[..name.len() - cut])
}

#[cfg(test)]
mod tests {
    use super::default_path;

    #[test]
    fn plural_of_the_uncapitalised_class() {
        let cases = [
            ("Customer", "customers"),
            ("OrderItem", "orderItems"),
            ("Category", "categories"),
            ("Survey", "surveys"),
            ("Address", "addresses"),
            ("OrderStatus", "orderStatuses"),
            ("Box", "boxes"),
            ("Analysis", "analyses"),
            ("Salesman", "salesmen"),
            ("Child", "children"),
            ("Hero", "heroes"),
            ("Portfolio", "portfolios"),
            ("Todo", "todos"),
            ("Person", "persons"),
        ];
        for (class, path) in cases {
            assert_eq!(default_path(class), path);
        }
    }
}
