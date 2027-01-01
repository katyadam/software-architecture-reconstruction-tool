mod rabbitmq;

use models::MessageEdge;
use tree_sitter::Tree;

use crate::extraction::message_edges::rabbitmq::RabbitMqEdgesExtractor;

pub struct MessageEdgesExtractor;

impl MessageEdgesExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<MessageEdge> {
        let mut edges = Vec::new();
        edges.extend(RabbitMqEdgesExtractor.extract(code, tree, file_name));
        edges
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

    #[test]
    fn rabbit_subscribe_decorator() {
        let code = r#"
import { RabbitSubscribe } from '@golevelup/nestjs-rabbitmq';

@Controller()
export class OrderController {
    @RabbitSubscribe({
        exchange: 'shop.topic',
        routingKey: 'shop.order.placed',
        queue: 'order',
    })
    async handleOrderPlaced(orderData) {}
}
"#;
        let edges = extract(code, "test.ts");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Consumer);
        assert_eq!(edges[0].exchange.as_deref(), Some("shop.topic"));
        assert_eq!(edges[0].routing_key.as_deref(), Some("shop.order.placed"));
        assert_eq!(edges[0].queue.as_deref(), Some("order"));
        assert_eq!(edges[0].destination, "shop.topic/shop.order.placed");
    }

    #[test]
    fn amqp_connection_publish() {
        let code = r#"
class IntermediaryService {
    async createOrder(orderData) {
        await this.amqpConnection.publish(
            'shop.topic',
            'shop.order.placed',
            orderData,
        );
    }
}
"#;
        let edges = extract(code, "test.js");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Producer);
        assert_eq!(edges[0].exchange.as_deref(), Some("shop.topic"));
        assert_eq!(edges[0].routing_key.as_deref(), Some("shop.order.placed"));
        assert_eq!(edges[0].destination, "shop.topic/shop.order.placed");
    }

    #[test]
    fn amqp_connection_publish_ts() {
        let code = r#"
class IntermediaryService {
    async createOrder(orderData: OrderDto): Promise<void> {
        await this.amqpConnection.publish(
            'shop.topic',
            'shop.order.placed',
            orderData,
        );
    }
}
"#;
        let edges = extract(code, "test.ts");
        assert_eq!(edges.len(), 1, "amqp publish should work in .ts files");
        assert_eq!(edges[0].role, MessageRole::Producer);
        assert_eq!(edges[0].exchange.as_deref(), Some("shop.topic"));
    }
}
