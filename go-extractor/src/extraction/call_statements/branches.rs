//! The statements of Go that have branches, and the ones that leave them.

use std::collections::HashSet;

use tree_sitter::Node;

use super::paths::To;
use crate::extraction::shared::{first_operand, node_text, operands};

/// Calls that do not return.
const EXITS: &[&str] = &["panic", "os.Exit", "log.Fatal", "log.Fatalf", "log.Fatalln"];

pub(super) struct Branches<'t> {
    pub(super) bodies: Vec<Node<'t>>,
    /// Does one of them always run?
    pub(super) is_exhaustive: bool,
}

/// The branches of `node`; its other children run before them.
pub(super) fn branches(node: Node<'_>) -> Option<Branches<'_>> {
    if !is_branching(node) {
        return None;
    }
    let part = |name| node.child_by_field_name(name);
    let (bodies, is_exhaustive) = match node.kind() {
        "if_statement" => {
            let other = part("alternative");
            let bodies = part("consequence").into_iter().chain(other).collect();
            (bodies, other.is_some())
        }
        // Without a condition it ends with a `break` only.
        "for_statement" => (Vec::from_iter(part("body")), operands(node).len() == 1),
        // Runs later, or never.
        "func_literal" => (Vec::from_iter(part("body")), false),
        kind => {
            let mut cases = operands(node);
            cases.retain(|child| child.kind().ends_with("_case"));
            let has_default = cases.iter().any(|case| case.kind() == "default_case");
            (cases, has_default || kind == "select_statement")
        }
    };
    Some(Branches {
        bodies,
        is_exhaustive,
    })
}

fn is_branching(node: Node) -> bool {
    let kinds = ["if_statement", "for_statement", "func_literal"];
    kinds.contains(&node.kind()) || is_switch(node)
}

fn is_switch(node: Node) -> bool {
    let kinds = [
        "expression_switch_statement",
        "type_switch_statement",
        "select_statement",
    ];
    kinds.contains(&node.kind())
}

/// The statements with branches in `function` that assign a variable.
pub(super) fn assigning(function: Node, code: &str) -> HashSet<usize> {
    let mut found = HashSet::new();
    // Most functions only declare: no need to walk them.
    let text = node_text(function, code).as_bytes();
    let assigns = |w: &[u8]| w[1] == b'=' && w[2] != b'=' && !b":=!<>".contains(&w[0]);
    if !text.windows(3).any(assigns) {
        return found;
    }
    // Each with the statement around it.
    let mut around: Vec<(usize, Option<usize>)> = Vec::new();
    let mut pending = vec![(function, None)];
    while let Some((node, mut outer)) = pending.pop() {
        if node.kind() == "assignment_statement" {
            let mut next = outer;
            while let Some((id, further)) = next.map(|at: usize| around[at]) {
                next = if found.insert(id) { further } else { None };
            }
        }
        if is_branching(node) {
            around.push((node.id(), outer));
            outer = Some(around.len() - 1);
        }
        let children = node.named_children(&mut node.walk()).collect::<Vec<_>>();
        pending.extend(children.into_iter().map(|child| (child, outer)));
    }
    found
}

/// Where control goes from a statement that leaves its block.
pub(super) struct Leave {
    pub(super) target: Option<usize>,
    pub(super) to: To,
    /// The nearest statement with branches around it.
    pub(super) branching: Option<usize>,
}

/// `None` if control goes on behind `node`.
pub(super) fn leave(node: Node, code: &str) -> Option<Leave> {
    let around = || std::iter::successors(node.parent(), |node| node.parent());
    let nearest = |is_target: &dyn Fn(&Node) -> bool| around().find(is_target).map(|n| n.id());
    let has_label = |target: &Node| {
        let label = first_operand(node).map(|label| node_text(label, code));
        let parent = target.parent().filter(|p| p.kind() == "labeled_statement");
        let own = parent.and_then(first_operand).map(|l| node_text(l, code));
        label.is_none() || own == label
    };
    let (target, to) = match node.kind() {
        "return_statement" => (nearest(&|n| n.kind() == "func_literal"), To::Behind),
        "break_statement" => {
            let is_target = |n: &Node| (is_loop(*n) || is_switch(*n)) && has_label(n);
            (nearest(&is_target), To::Behind)
        }
        "continue_statement" => (nearest(&|n| is_loop(*n) && has_label(n)), To::NextBody),
        "fallthrough_statement" => (nearest(&|n| is_switch(*n)), To::NextBody),
        "call_expression" if is_exit(node, code) => (None, To::Behind),
        _ => return None,
    };
    Some(Leave {
        target,
        to,
        branching: nearest(&|node| is_branching(*node)),
    })
}

pub(super) fn is_loop(node: Node) -> bool {
    node.kind() == "for_statement"
}

fn is_exit(call: Node, code: &str) -> bool {
    // Not `defer os.Exit(1)`.
    let is_statement = call
        .parent()
        .is_some_and(|p| p.kind() == "expression_statement");
    let function = call
        .child_by_field_name("function")
        .filter(|_| is_statement);
    function.is_some_and(|function| EXITS.contains(&node_text(function, code)))
}

#[cfg(test)]
mod tests {
    use crate::extraction::{block_scopes::tests::targets, extract_syntactic};

    /// The targets of `http.Get(url)` after `body`, sorted.
    fn after(body: &str) -> String {
        in_function(&format!("{body}; http.Get(url)"))
    }

    fn in_function(body: &str) -> String {
        let mut found = targets(&[&format!("func f(n int) {{ {body} }}")]);
        found.sort();
        found.join(" ")
    }

    #[test]
    fn each_branch_gives_its_value() {
        assert_eq!(after("url := \"A\"; if n { url = \"B\" }"), "A B");
        assert_eq!(after("var url string; if n { url = \"A\" }"), "A");
        assert_eq!(after("url := \"\"; if n { url = \"A\" }"), "A");
        let other = "if n { url = \"A\" } else if m { url = \"B\" }";
        assert_eq!(after(&format!("url := \"C\"; {other}")), "A B C");
        assert_eq!(
            after(&format!("url := \"C\"; {other} else {{ url = \"D\" }}")),
            "A B D"
        );
        let cases = "case 1: url = \"A\"; case 2: url = \"B\"";
        assert_eq!(
            after(&format!("url := \"C\"; switch n {{ {cases} }}")),
            "A B C"
        );
        let default = format!("url := \"C\"; switch n {{ {cases}; default: url = \"D\" }}");
        assert_eq!(after(&default), "A B D");
        let select = "url := \"C\"; select { case <-a: url = \"A\"; case <-b: url = \"B\" }";
        assert_eq!(after(select), "A B");
        assert_eq!(
            after("url := \"A\"; func() { url = \"B\"; return }()"),
            "A B"
        );
    }

    #[test]
    fn a_branch_that_leaves_gives_no_value() {
        for end in ["return", "panic(url)", "os.Exit(1)", "log.Fatal(url)"] {
            let body = format!("url := \"A\"; if n {{ url = \"X\"; g(url); {end} }}");
            assert_eq!(after(&body), "A", "{end}");
        }
        let deferred = "url := \"A\"; if n { defer log.Fatal(1); url = \"B\" }";
        assert_eq!(after(deferred), "A B");
        // The inner branch assigns nothing.
        assert_eq!(
            after("url := \"A\"; if n { url = \"B\"; if m { return } }"),
            "A B"
        );
        let both = "url := \"A\"; if n { url = \"X\"; if m { return } else { panic(1) } }";
        assert_eq!(after(both), "A X");
        // Code that never runs still has its call.
        assert_eq!(
            after("url := \"A\"; if n { url = \"X\"; return } else { return }"),
            "A"
        );
        assert_eq!(
            in_function("if n { url := \"A\"; url = \"B\"; return; http.Get(url) }"),
            "B"
        );
    }

    #[test]
    fn break_and_continue_lead_to_their_statement() {
        let cut = "if n { url = \"B\"; break }; url = \"C\"";
        assert_eq!(
            after(&format!("url := \"A\"; for range xs {{ {cut} }}")),
            "A B C"
        );
        assert_eq!(after(&format!("url := \"A\"; for {{ {cut} }}")), "B C");
        assert_eq!(
            after("url := \"A\"; switch n { case 1: if m { url = \"B\"; break }; return }"),
            "A B"
        );
        let next = "url := \"A\"; if n { url = \"X\"; g(url); continue }; http.Get(url)";
        assert_eq!(in_function(&format!("for range xs {{ {next} }}")), "A");
        // The next run starts with the values of this one, but not with unknown ones.
        let run = |end: &str| in_function(&format!("url := \"A\"; for range xs {{ {end} }}"));
        assert_eq!(run("http.Get(url); url = \"B\""), "A B");
        assert_eq!(run("if n { url = \"B\"; continue }; http.Get(url)"), "A B");
        assert_eq!(run("http.Get(url); url = page.Next"), "A");
        assert_eq!(run("http.Get(url); if n { url = \"B\"; break }"), "A");
        assert_eq!(run("for range ys { http.Get(url); url = \"B\" }"), "A B");
        let inner = "for { if n { url = \"B\"; break L }; url = \"C\"; return }";
        assert_eq!(
            after(&format!("url := \"A\"; L: for range xs {{ {inner} }}")),
            "A B"
        );
        let through = "case 1: url = \"B\"; fallthrough; case 2: http.Get(url)";
        assert_eq!(
            in_function(&format!("url := \"A\"; switch n {{ {through} }}")),
            "A B"
        );
    }

    #[test]
    fn values_of_one_branch_stay_together() {
        let pair = "host, path := \"a\", \"/1\"; if n { host, path = \"b\", \"/2\" }";
        assert_eq!(
            in_function(&format!("{pair}; http.Get(host + path)")),
            "a/1 b/2"
        );
        // The branch hides the variable of the function.
        assert_eq!(
            after("url := \"A\"; if n { url := \"B\"; url = \"C\"; g(url) }"),
            "A"
        );
        let many = "if n { url = \"B\" }; if n { err = \"c\" }; if n { x = \"d\" }";
        assert_eq!(after(&format!("url := \"A\"; {many}")), "A B");
    }

    #[test]
    fn a_default_of_the_environment_does_not_count() {
        let read = "if v := os.Getenv(\"X\"); v != \"\" { url = v }";
        assert_eq!(after(&format!("url := \"A\"; {read}")), "X");
        let default = "url := os.Getenv(\"X\"); if url == \"\" { url = \"A\" }";
        assert_eq!(after(default), "A");
        assert_eq!(after("url := \"A\"; if n { url = cfg.URL }"), "A cfg.URL");
        let text = "url := \"A\"; if n { url = \"http://BETA/i\" }";
        assert_eq!(after(text), "A http://BETA/i");
    }

    #[test]
    fn a_call_with_several_bodies_is_one_call() {
        let code = "package main\n\nimport (\n\t\"net/http\"\n\tamqp \"github.com/rabbitmq/amqp091-go\"\n)\n\n\
                    func F(ch *amqp.Channel, n bool) {\n\tbody := \"a\"\n\tif n {\n\t\tbody = \"b\"\n\t}\n\
                    \thttp.Post(\"http://beta/i\", \"text/plain\", body)\n\
                    \tch.Publish(\"orders\", \"new\", false, false, body)\n\
                    \tsend(ch, body, \"stock\")\n}\n\n\
                    func send(ch *amqp.Channel, body, to string) {\n\
                    \tch.Publish(to, \"new\", false, false, body)\n}\n";
        let record = extract_syntactic(code, "p/0.go").expect("Go source parses");
        let mut files = [record.into()];
        crate::extraction::identify(&mut files[0]);
        crate::extraction::resolve_project_message_edges(&mut files);
        assert_eq!(files[0].raw_restcalls.len(), 1);
        // One of `F`, one of `send`.
        assert_eq!(files[0].raw_message_edges.len(), 2);
    }
}
