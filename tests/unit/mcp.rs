use super::{tools::changes, *};

fn offline() -> Barbora {
    Barbora::new("https://barbora.lv", None)
}

fn ask(method: &str, params: Value) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
    handle(&offline(), &message).unwrap()
}

fn tool(name: &str, arguments: Value) -> (bool, String) {
    let reply = ask("tools/call", json!({"name": name, "arguments": arguments}));
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().unwrap().to_string();
    (result["isError"] == true, text)
}

#[test]
fn negotiates_a_handshake_version() {
    for (asked, agreed) in [
        ("2025-06-18", "2025-06-18"),
        ("2024-11-05", "2024-11-05"),
        ("2026-07-28", "2025-11-25"),
        ("2099-01-01", "2025-11-25"),
    ] {
        let reply = ask("initialize", json!({"protocolVersion": asked}));
        assert_eq!(reply["result"]["protocolVersion"], agreed);
        assert_eq!(reply["result"]["serverInfo"]["name"], "barbora-mcp");
        assert!(reply["result"].get("resultType").is_none());
    }
}

#[test]
fn answers_requests_without_a_handshake() {
    let discover = ask("server/discover", json!({}));
    assert_eq!(discover["result"]["resultType"], "complete");
    assert_eq!(discover["result"]["supportedVersions"][4], "2026-07-28");
    let meta = json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}});
    let list = ask("tools/list", meta)["result"].clone();
    assert_eq!(
        (list["resultType"].as_str(), list["ttlMs"].as_u64()),
        (Some("complete"), Some(0))
    );
    let future = json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2099-01-01"}});
    let refused = ask("tools/list", future);
    assert_eq!(refused["error"]["code"], -32022);
    assert_eq!(
        refused["error"]["data"]["supportedVersions"][0],
        "2024-11-05"
    );
    assert!(
        ask("tools/list", json!({}))["result"]
            .get("resultType")
            .is_none()
    );
}

#[test]
fn lists_strict_schemas_for_every_tool() {
    let tools = ask("tools/list", json!({}))["result"]["tools"].clone();
    let tools = tools.as_array().unwrap();
    assert_eq!(tools.len(), 9);
    for entry in tools {
        let name = entry["name"].as_str().unwrap();
        assert_eq!(
            entry["inputSchema"]["additionalProperties"], false,
            "{name}"
        );
        // Every listed tool is callable and rejects unknown arguments.
        let (is_error, text) = tool(name, json!({"bogus": 1}));
        assert!(
            is_error && text.starts_with("Unknown argument bogus. Expected: "),
            "{name}: {text}"
        );
    }
}

#[test]
fn lists_explicit_hints_for_every_tool() {
    let reply = ask("tools/list", json!({}));
    let tools = reply["result"]["tools"].as_array().unwrap();
    let expected = [
        ("search_products", true, false, true),
        ("get_product", true, false, true),
        ("add_to_cart", false, true, true),
        ("view_cart", true, false, true),
        ("save_cart", false, false, false),
        ("remove_from_cart", false, true, true),
        ("empty_cart", false, true, true),
        ("list_orders", true, false, true),
        ("get_order", true, false, true),
    ];
    assert_eq!(tools.len(), expected.len());
    for (name, read_only, destructive, idempotent) in expected {
        let entry = tools.iter().find(|t| t["name"] == name).expect(name);
        let hints = &entry["annotations"];
        assert_eq!(hints["readOnlyHint"], read_only, "{name}");
        assert_eq!(hints["destructiveHint"], destructive, "{name}");
        assert_eq!(hints["idempotentHint"], idempotent, "{name}");
        assert_eq!(hints["openWorldHint"], true, "{name}");
    }
}

#[test]
fn cart_writes_and_order_details_require_an_account() {
    let id = "123456789012345678";
    for (name, args) in [
        ("add_to_cart", json!({"id": id, "quantity": 2})),
        ("save_cart", json!({"name": "Groceries"})),
        ("remove_from_cart", json!({"id": id})),
        ("empty_cart", json!({})),
        ("get_order", json!({"orderId": "order-1"})),
    ] {
        let (is_error, text) = tool(name, args);
        assert!(
            is_error && text.starts_with("Barbora account setup required"),
            "{name}: {text}"
        );
    }
}

#[test]
fn reports_tool_failures_to_the_model() {
    let (is_error, text) = tool("view_cart", json!({}));
    assert!(is_error && text.starts_with("Barbora account setup required"));
    let (is_error, text) = tool("get_product", json!({"id": "12"}));
    assert!(is_error && text.contains("18-digit"));
    let (is_error, text) = tool("search_products", json!({"q": " ", "limit": 5}));
    assert!(is_error && text.contains("1–160"), "{text}");
    let (is_error, _) = tool("list_orders", json!({"limit": -1}));
    assert!(is_error);
    assert_eq!(
        ask("tools/call", json!({"name": "nope"}))["error"]["code"],
        -32602
    );
}

#[test]
fn reads_single_and_batch_cart_changes() {
    let single = changes(&json!({"id": "1"})).unwrap();
    assert_eq!((single[0].id.as_str(), single[0].quantity), ("1", 1.0));
    let batch =
        changes(&json!({"items": [{"id": "1", "quantity": 2}, {"id": "2", "quantity": 0.5}]}));
    assert_eq!(batch.unwrap()[1].quantity, 0.5);
    for bad in [
        json!({}),
        json!({"id": "1", "items": []}),
        json!({"quantity": 2, "items": [{"id": "1", "quantity": 2}]}),
        json!({"items": [{"id": "1", "quantity": 2, "qty": 3}]}),
        json!({"items": [{"id": "1"}]}),
        json!({"id": "1", "quantity": "2"}),
    ] {
        assert!(changes(&bad).is_err(), "{bad}");
    }
}

#[test]
fn handles_notifications_and_bad_messages() {
    let barbora = offline();
    assert!(
        respond(
            &barbora,
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        )
        .is_none()
    );
    assert!(respond(&barbora, br#"{"jsonrpc":"2.0","id":1,"result":{}}"#).is_none());
    let parse: Value = serde_json::from_str(&respond(&barbora, b"{").unwrap()).unwrap();
    assert_eq!(parse["error"]["code"], -32700);
    let batch: Value = serde_json::from_str(&respond(&barbora, b"[]").unwrap()).unwrap();
    assert_eq!(batch["error"]["code"], -32600);
    assert_eq!(ask("resources/list", json!({}))["error"]["code"], -32601);
    assert_eq!(ask("ping", json!({}))["result"], json!({}));
}

#[test]
fn rejects_malformed_messages_before_dispatch() {
    for mut request in [
        json!({"id":1}),
        json!({"jsonrpc":"1.0","id":1}),
        json!({"jsonrpc":"2.0","id":null}),
        json!({"jsonrpc":"2.0","id":[]}),
        json!({"jsonrpc":"2.0","id":1.5}),
    ] {
        request["method"] = json!("tools/call");
        request["params"] = json!({"name":"empty_cart"});
        assert_eq!(
            handle(&offline(), &request).unwrap()["error"]["code"],
            -32600
        );
    }
    assert_eq!(
        ask("tools/call", json!({"name":"empty_cart","arguments":null}))["error"]["code"],
        -32602
    );
}

#[test]
fn accepts_legacy_query_and_rejects_ambiguous_search() {
    assert_eq!(
        tool("search_products", json!({"query":" "})),
        tool("search_products", json!({"q":" "}))
    );
    assert!(
        tool("search_products", json!({"query":"milk","q":"milk"}))
            .1
            .contains("Unknown argument")
    );
}
