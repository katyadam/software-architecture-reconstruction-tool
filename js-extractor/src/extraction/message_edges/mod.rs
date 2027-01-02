mod kafka;

use models::MessageEdge;
use tree_sitter::Tree;

use crate::extraction::message_edges::kafka::KafkaEdgesExtractor;

pub struct MessageEdgesExtractor;

impl MessageEdgesExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<MessageEdge> {
        KafkaEdgesExtractor.extract(code, tree, file_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::MessageRole;
    use tree_sitter::Parser;

    fn parse(code: &str, file_name: &str) -> tree_sitter::Tree {
        let mut parser = Parser::new();
        if file_name.ends_with(".ts") || file_name.ends_with(".tsx") {
            parser
                .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
                .unwrap();
        } else {
            parser
                .set_language(&tree_sitter_javascript::LANGUAGE.into())
                .unwrap();
        }
        parser.parse(code, None).unwrap()
    }

    fn extract(code: &str, file_name: &str) -> Vec<MessageEdge> {
        let tree = parse(code, file_name);
        MessageEdgesExtractor.extract(code, &tree, file_name)
    }

    // ── @EventPattern ─────────────────────────────────────────────────────

    #[test]
    fn nestjs_event_pattern_string() {
        let code = r#"
import { EventPattern } from '@nestjs/microservices';

@Controller()
export class AppController {
    @EventPattern('order_created')
    handleOrderCreated(data) {}
}
"#;
        let edges = extract(code, "test.ts");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Consumer);
        assert_eq!(edges[0].destination, "order_created");
    }

    #[test]
    fn nestjs_event_pattern_template_literal() {
        let code = r#"
@Controller()
export class AppController {
    @EventPattern(`order_created`)
    handleOrderCreated(data) {}
}
"#;
        let edges = extract(code, "test.ts");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Consumer);
        assert_eq!(edges[0].destination, "order_created");
    }

    // ── @MessagePattern ───────────────────────────────────────────────────

    #[test]
    fn nestjs_message_pattern() {
        let code = r#"
@Controller()
export class AppController {
    @MessagePattern('CLIENT_CREATED_TOPIC')
    async handleClientCreated(message) {}
}
"#;
        let edges = extract(code, "test.ts");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Consumer);
        assert_eq!(edges[0].destination, "CLIENT_CREATED_TOPIC");
    }

    // ── ClientKafka.emit ──────────────────────────────────────────────────

    #[test]
    fn nestjs_client_kafka_emit_string() {
        let code = r#"
class AppService {
    createOrder() {
        this.billingClient.emit('order_created', new OrderCreatedEvent());
    }
}
"#;
        let edges = extract(code, "test.js");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Producer);
        assert_eq!(edges[0].destination, "order_created");
    }

    #[test]
    fn nestjs_client_kafka_emit_template_literal() {
        let code = r#"
class AppService {
    createOrder() {
        this.billingClient.emit(`order_created`, new OrderCreatedEvent());
    }
}
"#;
        let edges = extract(code, "test.js");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Producer);
        assert_eq!(edges[0].destination, "order_created");
    }

    // ── kafkajs producer.send ─────────────────────────────────────────────

    #[test]
    fn kafkajs_producer_send_string_topic() {
        let code = r#"
await producer.send({
    topic: 'my-topic',
    messages: [{ value: JSON.stringify(payload) }],
});
"#;
        let edges = extract(code, "test.js");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Producer);
        assert_eq!(edges[0].destination, "my-topic");
    }

    // ── kafkajs consumer.subscribe ────────────────────────────────────────

    #[test]
    fn kafkajs_consumer_subscribe_string_topic() {
        let code = r#"
await consumer.subscribe({
    topic: 'subscription-create',
    fromBeginning: true,
});
"#;
        let edges = extract(code, "test.js");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Consumer);
        assert_eq!(edges[0].destination, "subscription-create");
    }
}
