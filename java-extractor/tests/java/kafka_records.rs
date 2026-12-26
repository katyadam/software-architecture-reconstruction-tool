use java_extractor::extraction::extract_syntactic;
use models::MessageRole;

const IMPORTS: &str = "import org.apache.kafka.clients.producer.ProducerRecord;
import org.springframework.kafka.core.KafkaTemplate;
import org.springframework.kafka.support.KafkaHeaders;
";

/// The topics of all producers in a class with `members`.
fn topics_in(path: &str, imports: &str, members: &str) -> Vec<String> {
    let code = format!(
        "{imports}class S {{ KafkaTemplate<String, String> template; Producer<String, String> producer; {members} }}"
    );
    let file = extract_syntactic(&code, path).expect("Java code");
    let edges = file.raw_message_edges.into_iter().map(|edge| edge.item);
    let producers = edges.filter(|edge| edge.role == MessageRole::Producer);
    producers.filter_map(|edge| edge.topic).collect()
}

fn topics(members: &str) -> Vec<String> {
    topics_in("a/S.java", IMPORTS, members)
}

#[test]
fn a_sent_record_is_one_producer_of_its_topic() {
    for members in [
        r#"void go() { template.send(new ProducerRecord<>("orders", m)); }"#,
        r#"void go() { template.send(new ProducerRecord<String, a.b.C>("orders", 0, 1L, "k", m, h)); }"#,
        r#"void go() { template.send(new ProducerRecord("orders", m)); }"#,
        r#"void go() { producer.send(new org.apache.kafka.clients.producer.ProducerRecord<>("orders", m), done); }"#,
        r#"void go() { var r = new ProducerRecord<>("orders", m); r.headers().add("a", b); producer.send(r); }"#,
        r#"void go() { ProducerRecord<String, String> r; r = new ProducerRecord<>("orders", m); template.send(r); }"#,
        r#"ProducerRecord<String, String> r = new ProducerRecord<>("orders", ""); void go() { template.send(this.r); }"#,
        r#"ProducerRecord<String, String> make() { return new ProducerRecord<>("orders", m); } void go() { template.send(make()); }"#,
        r#"void go() { template.send(MessageBuilder.withPayload(m).setHeader(KafkaHeaders.TOPIC, "orders").build()); }"#,
    ] {
        assert_eq!(topics(members), ["\"orders\""], "{members}");
    }
}

#[test]
fn each_record_has_its_own_topic() {
    let members = r#"void go(String t, boolean b) { template.send(b ? new ProducerRecord<>("a", m) : new ProducerRecord<>(t, m)); }"#;
    assert_eq!(topics(members), ["\"a\"", "t"]);
    let members = r#"void go(int n) { template.send(switch (n) { case 1 -> new ProducerRecord<>("a", m); default -> new ProducerRecord<>("b", m); }); }"#;
    assert_eq!(topics(members), ["\"a\"", "\"b\""]);
}

#[test]
fn a_record_that_stays_where_it_is_made_is_no_producer() {
    for members in [
        r#"void go() { new ProducerRecord<>("orders", m); }"#,
        r#"void go() { ProducerRecord<String, String> r = new ProducerRecord<>("orders", m); log.info(r.topic()); }"#,
        r#"void go() { var r = new ProducerRecord<>("orders", "r", m); log.info(r.topic()); }"#,
        r#"void go() { var r = new ProducerRecord<>("orders", m); } void other(Object r) { log.info(r); }"#,
        r#"void go() { template.send(MessageBuilder.withPayload(m).setHeader(KafkaHeaders.KEY, "orders").build()); }"#,
    ] {
        assert_eq!(topics(members), [""; 0], "{members}");
    }
}

#[test]
fn a_project_class_of_that_name_is_no_record() {
    let members = r#"void go() { template.send(new ProducerRecord<>("orders", m)); }"#;
    let imports = "import com.acme.ProducerRecord;\nimport org.springframework.kafka.core.*;\n";
    assert_eq!(topics_in("a/S.java", imports, members), [""; 0]);
}

#[test]
fn a_record_in_test_code_is_no_producer() {
    let members = r#"void go() { template.send(new ProducerRecord<>("orders", m)); }"#;
    assert_eq!(
        topics_in("a/src/test/java/S.java", IMPORTS, members),
        [""; 0]
    );
}
