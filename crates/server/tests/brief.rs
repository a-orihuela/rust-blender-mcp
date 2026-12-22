//! The short definitions and `help`. No Blender needed.

mod support;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use support::Mcp;

fn tools(mcp: &mut Mcp) -> BTreeMap<String, Value> {
    let list = mcp.request("tools/list", json!({}))["tools"].take();
    let Value::Array(list) = list else {
        panic!("no tools: {list}")
    };
    list.into_iter()
        .map(|t| (t["name"].as_str().unwrap().to_string(), t))
        .collect()
}

/// The schema without its prose, which is all that `--definitions` may change.
fn bones(v: &Value, names: bool) -> Value {
    match v {
        Value::Object(map) => map
            .iter()
            .filter(|(k, _)| names || *k != "description")
            .map(|(k, v)| {
                let holds_names = !names && matches!(k.as_str(), "properties" | "$defs");
                (k.clone(), bones(v, holds_names))
            })
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(items) => items.iter().map(|v| bones(v, false)).collect(),
        other => other.clone(),
    }
}

#[test]
fn brief_definitions_only_lose_prose() {
    let brief = tools(&mut Mcp::serve(&[]));
    let full = tools(&mut Mcp::serve(&["--definitions", "full"]));
    assert!(brief.keys().eq(full.keys()));
    for (name, short) in &brief {
        assert_eq!(
            bones(&short["inputSchema"], false),
            bones(&full[name]["inputSchema"], false),
            "{name}"
        );
    }
    let size = |t: &BTreeMap<String, Value>| t.values().map(|v| v.to_string().len()).sum::<usize>();
    let (short, long) = (size(&brief), size(&full));
    assert!(short * 4 < long * 3, "brief {short}, full {long}");
}

#[test]
fn help_returns_what_was_cut() {
    let full = tools(&mut Mcp::serve(&["--definitions", "full"]));
    let mut mcp = Mcp::serve(&[]);
    for (name, tool) in &full {
        let (page, _) = mcp.ok("help", json!({"tool": name}));
        assert!(
            page.contains(tool["description"].as_str().unwrap()),
            "{name}"
        );
        for (arg, schema) in tool["inputSchema"]["properties"].as_object().unwrap() {
            assert!(page.contains(&format!("- {arg}: {schema}")), "{name}.{arg}");
        }
    }
    let (one, _) = mcp.ok("help", json!({"tool": "mesh_edit", "args": ["op"]}));
    assert!(
        one.contains("delete_pieces:") && !one.contains("- select:"),
        "{one}"
    );
    let (failed, text, _) = mcp.call("help", json!({"tool": "mesh"}));
    assert!(failed && text.contains("mesh_edit"), "{text}");
}
