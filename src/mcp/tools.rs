//! The tools: their schemas, argument checks and results.

use super::INVALID_PARAMS;
use crate::barbora::{self, Barbora, Change, Error, fail};
use serde_json::{Value, json};

/// What a tool does to the account, as MCP clients weigh it before calling.
enum Effect {
    Read,
    /// Sets state to the given values, so repeating it changes nothing more.
    Set,
    Create,
}

struct Tool {
    name: &'static str,
    description: &'static str,
    effect: Effect,
    properties: fn() -> Value,
    required: &'static [&'static str],
    run: fn(&Barbora, &Value) -> Result<Value, Error>,
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "search_products",
        description: "Search Barbora by local product name. Returns EUR prices, unit prices, order units and loyalty conditions. Status appears only for unavailable products.",
        effect: Effect::Read,
        properties: || {
            json!({
                "q": {"type": "string", "description": "Search term in the store’s local language."},
                "limit": {"type": "integer", "minimum": 1, "maximum": barbora::MAX_RESULTS, "description": "Default 20."}
            })
        },
        required: &["q"],
        run: |barbora, args| {
            Ok(json!(
                barbora.search(text(args, "q")?, count(args, "limit", 20)?)?
            ))
        },
    },
    Tool {
        name: "get_product",
        description: "Find a Barbora product by its numeric code.",
        effect: Effect::Read,
        properties: || json!({"id": {"type": "string"}}),
        required: &["id"],
        run: |barbora, args| barbora.product(text(args, "id")?),
    },
    Tool {
        name: "add_to_cart",
        description: "Set final quantities in the signed-in Barbora cart. Report success only when verified is true.",
        effect: Effect::Set,
        properties: || {
            json!({
                "id": {"type": "string", "description": "One product, or use items for a batch."},
                "quantity": {"type": "number", "description": "Final quantity for a single product. Defaults to one."},
                "items": {
                    "type": "array", "minItems": 1, "maxItems": barbora::MAX_ITEMS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string", "description": "Product ID as returned by search_products."},
                            "quantity": {"type": "number", "description": "Desired final amount in the product's advertised order unit."}
                        },
                        "required": ["id", "quantity"],
                        "additionalProperties": false
                    }
                }
            })
        },
        required: &[],
        run: |barbora, args| barbora.set_cart(&changes(args)?),
    },
    Tool {
        name: "view_cart",
        description: "Read the signed-in cart, quantities, availability and EUR total.",
        effect: Effect::Read,
        properties: || json!({}),
        required: &[],
        run: |barbora, _| barbora.cart(),
    },
    Tool {
        name: "save_cart",
        description: "Save the entire current Barbora cart as a new named list. For today use the store’s local date in YYYY-MM-DD. Verify cart contents first.",
        effect: Effect::Create,
        properties: || json!({"name": {"type": "string"}}),
        required: &["name"],
        run: |barbora, args| barbora.save_cart(text(args, "name")?),
    },
    Tool {
        name: "remove_from_cart",
        description: "Remove one product line from the signed-in cart.",
        effect: Effect::Set,
        properties: || json!({"id": {"type": "string"}}),
        required: &["id"],
        run: |barbora, args| barbora.remove(Some(text(args, "id")?)),
    },
    Tool {
        name: "empty_cart",
        description: "Remove every item. Only use when explicitly requested.",
        effect: Effect::Set,
        properties: || json!({}),
        required: &[],
        run: |barbora, _| barbora.remove(None),
    },
    Tool {
        name: "list_orders",
        description: "List recent Barbora orders, default 5.",
        effect: Effect::Read,
        properties: || json!({"limit": {"type": "integer", "minimum": 1, "maximum": barbora::MAX_ORDERS}}),
        required: &[],
        run: |barbora, args| Ok(json!(barbora.orders(count(args, "limit", 5)?)?)),
    },
    Tool {
        name: "get_order",
        description: "Read the purchases from a previous order.",
        effect: Effect::Read,
        properties: || json!({"orderId": {"type": "string"}}),
        required: &["orderId"],
        run: |barbora, args| barbora.order(text(args, "orderId")?),
    },
];

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, Error> {
    args[key]
        .as_str()
        .ok_or_else(|| fail(format!("Expected {key} as a string")))
}

fn count(args: &Value, key: &str, default: usize) -> Result<usize, Error> {
    match &args[key] {
        Value::Null => Ok(default),
        value => value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| fail(format!("Expected {key} as a whole number"))),
    }
}

pub(super) fn changes(args: &Value) -> Result<Vec<Change>, Error> {
    let change = |id: &str, quantity: f64| Change {
        id: id.into(),
        quantity,
    };
    match (&args["id"], &args["quantity"], &args["items"]) {
        (Value::Null, Value::Null, Value::Array(items)) => items
            .iter()
            .map(|item| {
                let extra = item.as_object().is_some_and(|item| item.len() > 2);
                match (item["id"].as_str(), item["quantity"].as_f64()) {
                    (Some(id), Some(quantity)) if !extra => Ok(change(id, quantity)),
                    _ => Err(fail("Each item needs only an id and a quantity")),
                }
            })
            .collect(),
        (Value::String(id), quantity, Value::Null) => {
            let quantity = match quantity {
                Value::Null => 1.0,
                value => value
                    .as_f64()
                    .ok_or_else(|| fail("Expected quantity as a number"))?,
            };
            Ok(vec![change(id, quantity)])
        }
        _ => Err(fail("Supply id and optional quantity, or items")),
    }
}

pub(super) fn list() -> Value {
    let tools: Vec<_> = TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": {
                    "type": "object",
                    "properties": (tool.properties)(),
                    "required": tool.required,
                    "additionalProperties": false
                },
                "annotations": {
                    "readOnlyHint": matches!(tool.effect, Effect::Read),
                    // Setting a final quantity can reduce an existing cart line.
                    "destructiveHint": matches!(tool.effect, Effect::Set),
                    "idempotentHint": !matches!(tool.effect, Effect::Create),
                    "openWorldHint": true
                }
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// Runs a tool. Its failures go back to the model as a tool result.
pub(super) fn call(barbora: &Barbora, params: &Value) -> Result<Value, (i64, String)> {
    let name = params["name"].as_str().unwrap_or_default();
    let tool = TOOLS
        .iter()
        .find(|tool| tool.name == name)
        .ok_or_else(|| (INVALID_PARAMS, format!("Unknown tool: {name}")))?;
    // Older clients send the original query alias. Keep one canonical schema.
    let mut args = params["arguments"].clone();
    if name == "search_products"
        && let Some(map) = args.as_object_mut()
        && !map.contains_key("q")
        && let Some(query) = map.remove("query")
    {
        map.insert("q".into(), query);
    }
    let args = &args;
    if params.get("arguments").is_some() && !args.is_object() {
        return Err((INVALID_PARAMS, "Tool arguments must be an object".into()));
    }
    let known = (tool.properties)();
    let known = known.as_object().expect("tool properties are an object");
    let unknown = args
        .as_object()
        .and_then(|args| args.keys().find(|key| !known.contains_key(*key)));
    let result = match unknown {
        Some(key) => {
            let expected: Vec<&str> = known.keys().map(String::as_str).collect();
            Err(fail(format!(
                "Unknown argument {key}. Expected: {}",
                expected.join(", ")
            )))
        }
        None => (tool.run)(barbora, args),
    };
    let (text, is_error) = match result {
        Ok(value) => (compact(value).to_string(), false),
        Err(error) => (error.to_string(), true),
    };
    Ok(json!({"content": [{"type": "text", "text": text}], "isError": is_error}))
}

/// Shortens a result for the model: drops null fields and writes whole
/// numbers without a decimal point.
fn compact(value: Value) -> Value {
    match value {
        Value::Object(map) => map
            .into_iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(key, value)| (key, compact(value)))
            .collect(),
        Value::Array(items) => items.into_iter().map(compact).collect(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e15 => json!(f as i64),
            _ => Value::Number(n),
        },
        other => other,
    }
}
