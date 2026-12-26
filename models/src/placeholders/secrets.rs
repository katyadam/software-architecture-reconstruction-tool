//! Which settings are secret, and what of a URL is.

/// Parts of keys whose values are secret, in lower case and without separators. Not a plain
/// `key`: `routing.key`.
const SECRETS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "credential",
    "passphrase",
    "apikey",
    "accesskey",
    "privatekey",
    "encryptionkey",
    "signingkey",
];
/// Words of keys that name a channel: `kafka.topic.password-reset`.
const CHANNELS: &[&str] = &[
    "topic",
    "queue",
    "exchange",
    "routing",
    "binding",
    "destination",
    "channel",
];
/// Words of keys that say where something is: `token.service.url`.
const ADDRESSES: &[&str] = &[
    "url", "uri", "host", "hostname", "port", "path", "address", "endpoint",
];

/// Does `key`, like `api.key`, `api-key`, `apiKey` or `API_KEY`, name a secret? Values reach the
/// output and external models, so a secret never becomes one.
pub(super) fn names_secret(key: &str) -> bool {
    let is_secret = |text: &str| SECRETS.iter().any(|secret| text.contains(secret));
    let (before, last) = key.rsplit_once('.').unwrap_or(("", key));
    let (before, last) = (words(before), words(last));
    let has = |words: &[String], known: &[&str]| {
        let is_known = |w: &String| known.contains(&w.as_str()) || known.contains(&singular(w));
        words.iter().any(is_known)
    };
    // `api.key` is one word.
    let all = [&before[..], &last[..]].concat();
    let (whole, end) = (last.concat(), all.concat());
    let is_pass = last.last().is_some_and(|word| word == "pass");
    if is_pass
        || SECRETS
            .iter()
            .any(|secret| singular(&end).ends_with(secret))
    {
        let is_whole =
            ["pass", "key"].contains(&whole.as_str()) || SECRETS.contains(&singular(&whole));
        // Below a channel word it is the name of one: `topic.forgot-password`.
        return is_whole || !has(&before, CHANNELS) || has(&last, CHANNELS);
    }
    is_secret(&end) && !has(&all, CHANNELS) && !has(&all, ADDRESSES)
}

fn singular(word: &str) -> &str {
    word.strip_suffix('s').unwrap_or(word)
}

/// The words of `key` in lower case and without digits: `tokenCreated-out-0` -> token, created,
/// out.
fn words(key: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut before = ' ';
    for c in key.chars() {
        if !c.is_alphabetic() || c.is_uppercase() && before.is_lowercase() {
            words.push(String::new());
        }
        if let Some(word) = words.last_mut().filter(|_| c.is_alphabetic()) {
            word.extend(c.to_lowercase());
        }
        before = c;
    }
    words.retain(|word| !word.is_empty());
    words
}

/// `http://user:password@host/a?token=x` -> `http://host/a?token=`.
pub(super) fn without_secrets(text: &str) -> String {
    let parts: Vec<&str> = text.split("://").collect();
    let is_url = parts.len() > 1;
    let cleaned = parts.iter().enumerate().map(|(i, part)| {
        let end = part.find(['/', '?', '#']).unwrap_or(part.len());
        let user = part[..end].rfind('@');
        let user = user.filter(|at| i > 0 || !is_url && part[..*at].contains(':'));
        without_secret_parameters(&part[user.map_or(0, |at| at + 1)..])
    });
    cleaned.collect::<Vec<_>>().join("://")
}

/// `text` with no value for each `name=value` whose name is one of a secret.
fn without_secret_parameters(text: &str) -> String {
    let ends = ['?', '&', ';'];
    let pairs = text.split_inclusive(ends);
    let cleaned = pairs.map(|pair| match pair.split_once('=') {
        Some((name, value)) if names_secret(name) => {
            format!("{name}={}", &value[value.trim_end_matches(ends).len()..])
        }
        _ => pair.to_string(),
    });
    cleaned.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_and_addresses_are_no_secrets() {
        for key in "kafka.topic.password rabbitmq.host.password rabbitmq.host.admin-password \
            KAFKA_TOPIC_PASSWORD kafka.topicPassword db.host.password1 url.tokens x.url.api-key \
            x.url.api.key support.token.value"
            .split_whitespace()
        {
            assert!(names_secret(key), "{key}");
        }
        for key in "kafka.topic.password-reset app.topics.tokenCreated password.reset.topic \
            password-reset.queue-name token.service.url token.baseUrl credentials.host \
            kafka.topic.forgot-password spring.cloud.stream.bindings.token-out-0.destination \
            TOKEN_SERVICE_HOST routing.key compass"
            .split_whitespace()
        {
            assert!(!names_secret(key), "{key}");
        }
    }
}
