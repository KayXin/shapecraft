#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use serde_json::{Value, json};
use shapecraft_kernel_occt::OcctKernel;

use crate::Server;

fn call(s: &mut Server, id: u64, method: &str, params: Value) -> Value {
    let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
    s.handle_line(&line).unwrap()
}

fn tool(s: &mut Server, name: &str, args: Value) -> Value {
    call(s, 9, "tools/call", json!({ "name": name, "arguments": args }))["result"].clone()
}

#[test]
fn an_agent_models_a_bracket_only_through_mcp() {
    let mut s = Server::headless(Arc::new(OcctKernel::new()));
    let init = call(&mut s, 1, "initialize", json!({ "protocolVersion": "2025-06-18" }));
    assert_eq!(init["result"]["serverInfo"]["name"], "shapecraft");
    assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    let tools = call(&mut s, 2, "tools/list", json!({}));
    assert!(tools["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "execute"));

    let exec = |s: &mut Server, c: &str, p: Value| tool(s, "execute", json!({ "command": c, "params": p }));
    exec(&mut s, "sketch", json!({ "plane": "xy" }));
    exec(&mut s, "rectangle", json!({ "center": [0, 0], "size": [40, 20] }));
    let r = exec(&mut s, "extrude", json!({ "sketch": 1, "region": 0, "distance": 5 }));
    assert!(r.get("isError").is_none(), "{r}");
    let info: Value = serde_json::from_str(tool(&mut s, "inspect", json!({}))["content"][0]["text"].as_str().unwrap()).unwrap();
    let body = &info["bodies"][0];
    assert!((body["volume_mm3"].as_f64().unwrap() - 4000.0).abs() < 1e-6);
    let top = body["faces"].as_array().unwrap().iter().find(|f| f["normal"] == json!([0.0, 0.0, 1.0])).unwrap()["face"].as_u64().unwrap();
    exec(&mut s, "sketch", json!({ "body": body["id"], "face": top }));
    exec(&mut s, "circle", json!({ "center": [0, 0], "radius": 3 }));
    exec(&mut s, "extrude", json!({ "sketch": 3, "region": 0, "distance": -5 }));
    let info: Value = serde_json::from_str(tool(&mut s, "inspect", json!({}))["content"][0]["text"].as_str().unwrap()).unwrap();
    let v = info["bodies"][0]["volume_mm3"].as_f64().unwrap();
    assert!((v - (4000.0 - std::f64::consts::PI * 9.0 * 5.0)).abs() < 1e-3, "{v}");

    let bad = exec(&mut s, "fillet", json!({ "body": 2, "radius": 500 }));
    assert_eq!(bad["isError"], true);
}

#[test]
fn protocol_errors() {
    let mut s = Server::headless(Arc::new(OcctKernel::new()));
    assert_eq!(call(&mut s, 1, "nope", json!({}))["error"]["code"], -32601);
    assert_eq!(call(&mut s, 2, "tools/call", json!({ "name": "nope" }))["error"]["code"], -32602);
    assert_eq!(call(&mut s, 3, "tools/call", json!({ "name": "execute", "arguments": [] }))["error"]["code"], -32602);
    assert_eq!(s.handle_line("{not json").unwrap()["error"]["code"], -32700);
    let r = tool(&mut s, "execute", json!({}));
    assert_eq!(r["isError"], true);
}

/// A stand-in for the app's control channel: answers each method from a script, and records what was asked.
fn fake_app(answers: Vec<(&'static str, Value)>) -> (String, std::sync::mpsc::Receiver<Value>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut out = stream.try_clone().unwrap();
        let mut answers = answers.into_iter();
        for line in BufReader::new(stream).lines() {
            let req: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let (method, result) = answers.next().unwrap_or(("", Value::Null));
            assert_eq!(req["method"], method, "{req}");
            tx.send(req.clone()).unwrap();
            writeln!(out, "{}", json!({ "id": req["id"], "result": result })).unwrap();
        }
    });
    (addr, rx)
}

#[test]
fn a_paid_plugin_run_waits_for_the_persons_allow() {
    let (addr, asked) = fake_app(vec![
        ("plugins.run", json!({ "needs_approval": { "request": 7, "with": "OpenAI", "what": "1 picture with GPT Image 2" } })),
        ("plugins.approval", json!({ "state": "waiting" })),
        ("plugins.approval", json!({ "state": "running", "progress": -1.0 })),
        ("plugins.approval", json!({ "state": "done", "answer": { "message": "Done." }, "results": ["/nowhere/1.png"] })),
    ]);
    let mut s = Server::bridge(Arc::new(OcctKernel::new()), addr);
    let r = tool(&mut s, "plugin_run", json!({ "plugin": "generative-render", "action": "generate" }));
    assert!(r.get("isError").is_none(), "{r}");
    assert!(r["content"][0]["text"].as_str().unwrap().contains("/nowhere/1.png"));
    let first = asked.recv().unwrap();
    assert_eq!(first["params"]["action"], "generate");
    assert_eq!(asked.iter().take(3).filter(|r| r["params"]["request"] == 7).count(), 3);
}

#[test]
fn dont_allow_means_nothing_was_made() {
    let (addr, _asked) = fake_app(vec![
        ("plugins.run", json!({ "needs_approval": { "request": 1 } })),
        (
            "plugins.approval",
            json!({ "state": "denied", "reason": "The person chose Don't Allow in ShapeCraft. Nothing was made or spent." }),
        ),
    ]);
    let mut s = Server::bridge(Arc::new(OcctKernel::new()), addr);
    let r = tool(&mut s, "plugin_run", json!({ "plugin": "generative-render", "action": "generate" }));
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"].as_str().unwrap().contains("Don't Allow"));
}

#[test]
fn a_free_plugin_run_answers_at_once() {
    let (addr, _asked) = fake_app(vec![("plugins.run", json!({ "answer": { "message": "2 pictures." }, "results": [] }))]);
    let mut s = Server::bridge(Arc::new(OcctKernel::new()), addr);
    let r = tool(&mut s, "plugin_run", json!({ "plugin": "generative-render", "action": "generate" }));
    assert!(r["content"][0]["text"].as_str().unwrap().starts_with("2 pictures."), "{r}");
}

/// Several plugin runs at once: each gets a connection of its own, and a quick one is answered while a slow one still
/// runs.
#[test]
fn plugin_runs_go_on_side_by_side() {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let stream = stream.unwrap();
            std::thread::spawn(move || {
                let mut out = stream.try_clone().unwrap();
                let mut slow = false;
                let started = std::time::Instant::now();
                for line in BufReader::new(stream).lines() {
                    let req: Value = serde_json::from_str(&line.unwrap()).unwrap();
                    let result = match req["method"].as_str().unwrap() {
                        "plugins.run" => {
                            assert_eq!(req["params"]["poll"], true);
                            slow = req["params"]["action"] == "slow";
                            json!({ "started": { "request": n } })
                        }
                        _ if slow && started.elapsed().as_millis() < 2500 => json!({ "state": "running", "progress": -1.0 }),
                        _ => {
                            json!({ "state": "done", "answer": { "message": if slow { "slow done" } else { "quick done" } }, "results": [] })
                        }
                    };
                    writeln!(out, "{}", json!({ "id": req["id"], "result": result })).unwrap();
                }
            });
        }
    });
    #[derive(Clone, Default)]
    struct Out(Arc<std::sync::Mutex<Vec<u8>>>);
    impl Write for Out {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let call = |id: u32, action: &str| {
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": "plugin_run", "arguments": { "plugin": "generative-render", "action": action } } })
        .to_string()
    };
    let input = format!("{}\n{}\n", call(1, "slow"), call(2, "quick"));
    let out = Out::default();
    let mut s = Server::bridge(Arc::new(OcctKernel::new()), addr);
    s.run(std::io::Cursor::new(input), out.clone()).unwrap();
    let text = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
    let ids: Vec<i64> = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, [2, 1], "the quick run comes back first: {text}");
    assert!(text.contains("slow done") && text.contains("quick done"), "{text}");
}
