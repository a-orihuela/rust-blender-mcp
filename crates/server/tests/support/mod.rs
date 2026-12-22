//! A client of the server over stdio, for the end-to-end tests of this fork.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct Mcp {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Mcp {
    /// A server with its own headless Blender.
    #[allow(dead_code, reason = "not every test needs Blender")]
    pub fn launch() -> Self {
        let mut mcp = Self::serve(&[]);
        mcp.ok("session", json!({"action": "launch", "headless": true}));
        mcp
    }

    /// A server without Blender.
    pub fn serve(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_rust-blender-mcp"))
            .arg("--factory-startup")
            .args(args)
            .env_remove("BMCP_DEFINITIONS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("server starts");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut mcp = Self {
            child,
            stdin,
            stdout,
            next: 1,
        };
        mcp.request("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "rig", "version": "0"}}));
        mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        mcp
    }

    fn send(&mut self, msg: &Value) {
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            assert!(
                self.stdout.read_line(&mut line).unwrap() > 0,
                "the server stopped"
            );
            let reply: Value = serde_json::from_str(&line).unwrap();
            if reply["id"] == json!(id) {
                return reply["result"].clone();
            }
        }
    }

    /// (failed, text, structured data)
    pub fn call(&mut self, tool: &str, args: Value) -> (bool, String, Value) {
        let r = self.request("tools/call", json!({"name": tool, "arguments": args}));
        let text = r["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        (r["isError"] == true, text, r["structuredContent"].clone())
    }

    pub fn ok(&mut self, tool: &str, args: Value) -> (String, Value) {
        let (failed, text, data) = self.call(tool, args);
        assert!(!failed, "{tool}: {text}");
        (text, data)
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.request(
            "tools/call",
            json!({"name": "session", "arguments": {"action": "close"}}),
        );
        let _ = self.child.kill();
    }
}
