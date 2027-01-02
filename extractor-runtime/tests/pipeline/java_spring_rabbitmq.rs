//! RabbitMQ in Java: queues, exchanges and bindings that Spring beans declare (#410).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::pass_module::PerFileModuleConsts,
    placeholders::{bind_configuration, scopes_in_memory},
};

const BEANS: &str = r#"@Bean TopicExchange events() { return new TopicExchange("x", true, false); }
    @Bean Queue orders() { return QueueBuilder.durable("q").withArgument("a", 1).build(); }"#;
const BINDING: &str = "Binding x k q";

/// Exchange, routing key and queue of each binding in the files of one service, `A` and `B`.
fn bindings(classes: &[&str]) -> Vec<String> {
    let files = ["s/A.java", "s/B.java"].into_iter().zip(classes);
    let files = files.map(|(path, members)| {
        let name = &path[2..3];
        (path, format!("package p; class {name} {{ {members} }}"))
    });
    let files = Vec::from_iter(files.map(|(path, code)| (path.to_string(), code)));
    let records = files.iter();
    let records = records.map(|(path, code)| dispatch_syntactic(code, path).unwrap().unwrap());
    let mut records = Vec::from_iter(records);
    bind_configuration(&mut records, &scopes_in_memory(&files));
    let (none, consts) = (HashMap::new(), PerFileModuleConsts::default());
    let edges = evaluate(&build_project_ir(records), &none, &HashMap::new(), &consts).message_edges;
    let found = edges.iter().map(|e| {
        let fields = [&e.exchange, &e.routing_key, &e.queue];
        let [x, k, q] = fields.map(|field| field.as_deref().unwrap_or("-"));
        format!("{:?} {x} {k} {q}", e.role)
    });
    let mut found = Vec::from_iter(found.filter(|edge| edge.starts_with("Binding")));
    found.sort();
    found
}

/// A bean method with `parameters` that gives `binding`.
fn bean(parameters: &str, binding: &str) -> String {
    format!("@Bean Binding b({parameters}) {{ return {binding}; }}")
}

#[test]
fn a_binding_of_beans() {
    for (parameters, binding) in [
        (
            "",
            r#"BindingBuilder.bind(orders()).to(this.events()).with("k")"#,
        ),
        (
            "Queue q, Exchange e",
            r#"BindingBuilder.bind(q).to(e).with("k").noargs()"#,
        ),
        (
            "",
            r#"BindingBuilder.bind(new Queue("q")).to(new DirectExchange("x")).with("k")"#,
        ),
    ] {
        let bean = bean(parameters, binding);
        assert_eq!(bindings(&[&format!("{BEANS} {bean}")]), [BINDING], "{bean}");
    }
    let both = bean(
        "Queue q, TopicExchange e",
        r#"BindingBuilder.bind(q).to(e).with("k")"#,
    );
    assert_eq!(bindings(&[BEANS, &both]), [BINDING]);
    let keys = r#"for (String k : List.of("a", "b")) all.add(BindingBuilder.bind(orders()).to(events()).with(k));"#;
    let found = bindings(&[&format!("{BEANS} void all() {{ {keys} }}")]);
    assert_eq!(found, ["Binding x a q", "Binding x b q"]);
}

#[test]
fn the_name_or_the_qualifier_decides_between_beans() {
    let beans = format!(r#"{BEANS} @Bean Queue other() {{ return new Queue("o"); }}"#);
    for (queue, want) in [
        ("Queue orders", vec![BINDING]),
        (r#"@Qualifier("orders") Queue other"#, vec![BINDING]),
        ("Queue other", vec!["Binding x k o"]),
        ("Queue q", vec![]),
    ] {
        let name = queue.rsplit(' ').next().unwrap();
        let binding = format!(r#"BindingBuilder.bind({name}).to(events()).with("k")"#);
        let found = bindings(&[&format!("{beans} {}", bean(queue, &binding))]);
        assert_eq!(found, want, "{queue}");
    }
}

#[test]
fn no_binding_without_sure_names() {
    for (beans, binding) in [
        ("", "BindingBuilder.bind(q()).to(x())"),
        // The other way round: exchange to exchange, and a queue as exchange.
        ("", "BindingBuilder.bind(events()).to(events())"),
        ("", "BindingBuilder.bind(orders()).to(orders())"),
        // The name is a variable of the other method.
        (
            r#"@Bean Queue q() { String n = name(); return new Queue(n); }"#,
            "BindingBuilder.bind(q()).to(events())",
        ),
        (
            r#"@Bean Queue q() { return a ? new Queue("a") : new Queue("b"); }"#,
            "BindingBuilder.bind(q()).to(events())",
        ),
        (
            r#"@Bean Queue q() { return new Queue(""); }"#,
            "BindingBuilder.bind(q()).to(events())",
        ),
        (
            r#"@Bean Queue q() { return new Queue("a,b"); }"#,
            "BindingBuilder.bind(q()).to(events())",
        ),
        // Not the method of the bean, or not its result.
        (
            "Queue orders(String n) { return new Queue(n); }",
            r#"BindingBuilder.bind(orders("a")).to(events())"#,
        ),
        ("", "BindingBuilder.bind(orders().copy()).to(events())"),
        ("", "MyBindingBuilder.bind(orders()).to(events())"),
    ] {
        let code = format!("{BEANS} {beans} {}", bean("", binding));
        assert!(bindings(&[&code]).is_empty(), "{beans} {binding}");
    }
    let code = r#"@Bean Binding b(Queue q) { q = o(); return BindingBuilder.bind(q).to(events()).with("k"); }"#;
    assert!(bindings(&[&format!("{BEANS} {code}")]).is_empty());
    // The declared type of the bean is wider than that of the parameter.
    let code = bean("TopicExchange e", "BindingBuilder.bind(orders()).to(e)");
    let wider = r#"@Bean Exchange e() { return new TopicExchange("y"); }"#;
    assert_eq!(
        bindings(&[&format!("{BEANS} {wider} {code}")]),
        ["Binding y - q"]
    );
    // `q` gets the value that a caller passes.
    let helper =
        r#"Binding make(Queue q) { return BindingBuilder.bind(q).to(events()).with("k"); }"#;
    assert!(bindings(&[&format!("{BEANS} {helper}")]).is_empty());
    let other = r#"Queue dead = new Queue("q"); return make("o");"#;
    let code = format!(
        "@Bean Queue o() {{ {other} }} {}",
        bean("", "BindingBuilder.bind(o()).to(new FanoutExchange(\"x\"))")
    );
    assert!(bindings(&[&code]).is_empty());
    // The constant of another class is not seen by this name.
    let beans = r#"static final String N = "q"; @Bean Queue q() { return new Queue(N); }"#;
    let binding = bean(
        "Queue q",
        r#"BindingBuilder.bind(q).to(new FanoutExchange("x"))"#,
    );
    assert!(bindings(&[beans, &binding]).is_empty());
    assert_eq!(
        bindings(&[&format!("{beans} {binding}")]),
        ["Binding x - q"]
    );
}
