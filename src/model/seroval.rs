use super::*;

/// References (`t: 4`) expand to copies of earlier nodes, so a few kilobytes could
/// otherwise decode into gigabytes. Real schedule weeks stay below 20 000 nodes.
const MAX_SEROVAL_NODES: usize = 1 << 20;

/// Characters seroval escapes in every string node (`serializeString`), in the order
/// `deserializeString` matches them.
const SEROVAL_ESCAPES: [(&str, char); 10] = [
    ("\\\\", '\\'),
    ("\\\"", '"'),
    ("\\n", '\n'),
    ("\\r", '\r'),
    ("\\b", '\u{8}'),
    ("\\t", '\t'),
    ("\\f", '\u{c}'),
    ("\\u2028", '\u{2028}'),
    ("\\u2029", '\u{2029}'),
    ("\\x3C", '<'),
];

/// seroval `serializeString`: strings sent to a server function must be escaped exactly as the
/// website escapes them, because the server unescapes every string node it receives.
pub fn seroval_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match SEROVAL_ESCAPES.iter().find(|(_, raw)| *raw == c) {
            Some((escaped, _)) => out.push_str(escaped),
            None => out.push(c),
        }
    }
    out
}

/// seroval `deserializeString`: left-to-right, unknown sequences stay as they are.
pub fn seroval_unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        match SEROVAL_ESCAPES
            .iter()
            .find(|(escaped, _)| tail.starts_with(escaped))
        {
            Some((escaped, raw)) => {
                out.push(*raw);
                rest = &tail[escaped.len()..];
            }
            None => {
                out.push('\\');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A server function argument: the platform validates types, so ids go as numbers.
#[derive(Clone, Copy, Debug)]
pub enum Field<'a> {
    Text(&'a str),
    Number(i64),
}

/// Server function payload: `{ data: { field: value, ... } }` serialized as a seroval tree,
/// framed the way the website's own client sends it.
pub fn seroval_fields(fields: &[(&str, Field)]) -> Value {
    let (keys, values): (Vec<_>, Vec<_>) = fields
        .iter()
        .map(|(key, value)| {
            (
                seroval_escape(key),
                match value {
                    Field::Text(text) => serde_json::json!({ "t": 1, "s": seroval_escape(text) }),
                    Field::Number(number) => serde_json::json!({ "t": 0, "s": number }),
                },
            )
        })
        .unzip();
    serde_json::json!({
        "t": {
            "t": 10, "i": 0, "p": {
                "k": ["data"],
                "v": [{ "t": 10, "i": 1, "p": { "k": keys, "v": values }, "o": 0 }]
            },
            "o": 0
        },
        "f": 127,
        "m": []
    })
}

/// Decode a seroval tree (TanStack Start server function wire format) into plain JSON.
/// A request frame `{ t, f, m }` is unwrapped, and so is a `{ result }` envelope.
pub fn decode_seroval(raw: &Value) -> Result<Value> {
    let root = match raw.get("t") {
        Some(node @ Value::Object(_)) if raw.get("f").is_some() => node,
        _ => raw,
    };
    let mut decoder = Seroval::default();
    Ok(match decoder.decode(root)? {
        Value::Object(mut map) if map.contains_key("result") => {
            map.remove("result").unwrap_or_default()
        }
        decoded => decoded,
    })
}

#[derive(Default)]
struct Seroval {
    /// Node id -> decoded value and the number of nodes it expands to.
    nodes_by_id: HashMap<i64, (Value, usize)>,
    nodes: usize,
}

impl Seroval {
    // seroval `SerovalNodeType` values that can occur in JSON-compatible payloads.
    const NUMBER: i64 = 0;
    const STRING: i64 = 1;
    const CONSTANT: i64 = 2;
    const BIGINT: i64 = 3;
    const DATE: i64 = 5;
    const SET: i64 = 7;
    const MAP: i64 = 8;
    const ARRAY: i64 = 9;
    const OBJECT: i64 = 10;
    const NULL_CONSTRUCTOR: i64 = 11;

    fn charge(&mut self, nodes: usize) -> Result<()> {
        self.nodes = self.nodes.saturating_add(nodes);
        ensure!(
            self.nodes <= MAX_SEROVAL_NODES,
            "server response exceeds {MAX_SEROVAL_NODES} nodes"
        );
        Ok(())
    }

    fn decode(&mut self, node: &Value) -> Result<Value> {
        self.charge(1)?;
        let start = self.nodes;
        let map = match node {
            Value::Object(map) => map,
            Value::Array(items) => return self.list(items),
            primitive => return Ok(primitive.clone()),
        };
        let id = map.get("i").and_then(Value::as_i64);
        // Indexed values (`t: 4`) and repeated ids point at an already decoded node.
        if let Some(id) = id
            && let Some(size) = self.nodes_by_id.get(&id).map(|(_, size)| *size)
        {
            self.charge(size)?;
            return Ok(self.nodes_by_id[&id].0.clone());
        }
        let Some(kind) = map.get("t").and_then(Value::as_i64) else {
            // Plain JSON around the tree, such as an already unwrapped envelope.
            let mut out = serde_json::Map::with_capacity(map.len());
            for (key, value) in map {
                out.insert(key.clone(), self.decode(value)?);
            }
            return Ok(Value::Object(out));
        };
        let value = match kind {
            Self::STRING => Value::String(seroval_unescape(
                map.get("s").and_then(Value::as_str).unwrap_or_default(),
            )),
            Self::NUMBER | Self::BIGINT | Self::DATE => map.get("s").cloned().unwrap_or_default(),
            Self::CONSTANT => match map.get("s").and_then(Value::as_i64) {
                Some(2) => Value::Bool(true),
                Some(3) => Value::Bool(false),
                _ => Value::Null,
            },
            Self::ARRAY | Self::SET => self.list(
                map.get("a")
                    .and_then(Value::as_array)
                    .map_or(&[], Vec::as_slice),
            )?,
            Self::OBJECT | Self::NULL_CONSTRUCTOR => self.properties(map.get("p"), false)?,
            Self::MAP => self.properties(map.get("e"), true)?,
            // Promises, streams, symbols and dangling references carry no schedule data.
            _ => Value::Null,
        };
        if let Some(id) = id {
            let size = self.nodes - start + 1;
            self.nodes_by_id.insert(id, (value.clone(), size));
        }
        Ok(value)
    }

    fn list(&mut self, items: &[Value]) -> Result<Value> {
        items
            .iter()
            .map(|item| self.decode(item))
            .collect::<Result<_>>()
            .map(Value::Array)
    }

    /// Object properties carry escaped string keys; `Map` entries carry key nodes.
    fn properties(&mut self, record: Option<&Value>, key_nodes: bool) -> Result<Value> {
        let field = |name: &str| record.and_then(|r| r.get(name)).and_then(Value::as_array);
        let (Some(keys), Some(values)) = (field("k"), field("v")) else {
            return Ok(Value::Object(serde_json::Map::new()));
        };
        let mut out = serde_json::Map::with_capacity(keys.len());
        for (key, value) in keys.iter().zip(values) {
            let key = if key_nodes {
                match self.decode(key)? {
                    Value::String(key) => key,
                    Value::Number(key) => key.to_string(),
                    _ => continue,
                }
            } else if let Some(key) = key.as_str() {
                seroval_unescape(key)
            } else {
                continue;
            };
            out.insert(key, self.decode(value)?);
        }
        Ok(Value::Object(out))
    }
}
