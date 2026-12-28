//! Real one-shot and long-lived transports, with the embedding model disabled.
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

const BASE: &str = "def refund_invoice():\n    return 'original'\n";
const EDIT: &str = "\n\ndef refund_invoice():\n    return '預覽'\n";

fn repomap(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_repomap"));
    cmd.current_dir(root)
        .env_remove("REPOMAP_ROOT")
        .env_remove("LOCUS_ROOT")
        .env_remove("CODERAG_ROOT")
        .env("REPOMAP_CACHE_DIR", root.parent().unwrap().join("cache"))
        .env("REPOMAP_EMBED", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    cmd
}

fn assert_hit(result: &Value, file: &str, start: usize) {
    let hits = result["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{result}");
    assert_eq!(hits[0]["file"], file, "{result}");
    assert_eq!(hits[0]["start"], start, "{result}");
}

#[test]
fn cli_reads_complete_utf8_stdin_without_writing_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("app.py"), BASE).unwrap();
    let args = ["context", "--live", "--query", "refund_invoice"];
    let run = |source: &[u8]| {
        let mut child =
            repomap(&root).args(args).args(["--buffer", "app.py", "--json", "--limit", "1"]).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(source).unwrap();
        child.wait_with_output().unwrap()
    };
    let result = run(EDIT.as_bytes());
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_hit(&serde_json::from_slice(&result.stdout).unwrap(), "app.py", 3);
    assert!(!run(&[0xff]).status.success());
    assert_eq!(fs::read_to_string(root.join("app.py")).unwrap(), BASE);
    let text = repomap(&root).args(args).output().unwrap();
    assert!(text.status.success());
    assert!(String::from_utf8(text.stdout).unwrap().contains("app.py:1"));
    for invalid in [&["context", "--live", "app.py"][..], &["context", "--query", "task", "--buffer", "app.py"]] {
        assert!(!repomap(&root).args(invalid).output().unwrap().status.success());
    }
}

struct Mcp {
    process: Child,
    lines: Receiver<String>,
    id: u32,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Mcp {
    fn connect(root: &Path) -> Self {
        let mut process = repomap(root).args(["mcp", "--root"]).arg(root).spawn().unwrap();
        let stdout = process.stdout.take().unwrap();
        let (send, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut mcp = Self { process, lines, id: 0 };
        let init = json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"editor","version":"1"}});
        mcp.rpc("initialize", init);
        mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        mcp
    }

    fn send(&mut self, message: Value) {
        writeln!(self.process.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let line = self.lines.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
            let mut reply: Value = serde_json::from_str(&line).unwrap();
            if reply["id"] == self.id {
                assert!(reply["error"].is_null(), "{reply}");
                return reply["result"].take();
            }
        }
    }

    fn context(&mut self, args: Value) -> Value {
        self.rpc("tools/call", json!({"name":"context","arguments":args}))
    }

    fn live(&mut self, mut args: Value) -> Value {
        args["live"] = json!(true);
        args["query"] = json!("refund_invoice");
        args["format"] = json!("json");
        args["limit"] = json!(1);
        let result = self.context(args);
        assert_ne!(result["isError"], true, "{result}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

#[test]
fn mcp_live_scopes_buffers_to_one_call_and_observes_disk_edits() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("one");
    let b = dir.path().join("two");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(a.join("app.py"), BASE).unwrap();
    fs::write(b.join("other.py"), BASE).unwrap();
    fs::write(a.join("repomap.workspace.toml"), "roots = [\"../two\"]\n").unwrap();
    let mut client = Mcp::connect(&a);
    let list = client.rpc("tools/list", json!({}));
    let tools = list["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 6);
    let context = tools.iter().find(|t| t["name"] == "context").unwrap();
    let props = &context["inputSchema"]["properties"];
    assert_eq!(props["live"]["type"], "boolean");
    assert_eq!(props["buffer"]["required"], json!(["path", "source"]));

    assert_hit(&client.live(json!({})), "app.py", 1);
    assert_hit(&client.live(json!({"buffer":{"path":"app.py","source":EDIT}})), "app.py", 3);
    assert_hit(&client.live(json!({"root":b})), "other.py", 1);
    assert_hit(&client.live(json!({})), "app.py", 1);
    assert_eq!(fs::read_to_string(a.join("app.py")).unwrap(), BASE);
    for args in [
        json!({"live":true,"target":"app.py"}),
        json!({"live":true,"query":"x","limit":0}),
        json!({"live":true,"query":"x","buffer":{"path":"app.py"}}),
        json!({"live":true,"query":"x","buffer":{"path":"../two/other.py","source":EDIT}}),
        json!({"query":"x","buffer":{"path":"app.py","source":EDIT}}),
    ] {
        assert_eq!(client.context(args)["isError"], true);
    }
    fs::write(a.join("app.py"), EDIT).unwrap();
    // Notifications are asynchronous. A fresh query must converge to the new base.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let result = client.live(json!({}));
        if result["hits"][0]["start"] == 3 {
            assert_hit(&result, "app.py", 3);
            break;
        }
        assert!(Instant::now() < deadline, "still serving old base: {result}");
        thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn changed_rust_inputs_follow_owner_paths_and_reverts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    fs::create_dir_all(root.join("src")).unwrap();
    let input = root.join("x.bin");
    fs::write(&input, [255, 0]).unwrap();
    fs::write(root.join("src/x.bin"), [255, 0]).unwrap();
    fs::write(
        root.join("src/lib.rs"),
        r##"/* include_bytes!("../x.bin") */
const A: &str = r#"include!("../x.bin")"#;
const B: &[u8] = include_bytes /* gap */ ![
    r#".././x.bin"#, ];
fn check() { assert_eq!(B, include_bytes!("../\x78.bin")); }
const C: &[u8] = include_bytes!("x.bin");
const D: &[u8] = include_bytes!(concat!("../", "x.bin"));
"##,
    )
    .unwrap();
    for args in [
        vec!["init", "-q"],
        vec!["add", "."],
        vec!["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "base"],
    ] {
        assert!(Command::new("git").current_dir(&root).args(args).status().unwrap().success());
    }
    let sites = || {
        let output = repomap(&root).args(["impact", "--changed", "--json"]).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["rust_inclusions"].take()
    };
    for n in [1, 2] {
        fs::write(&input, [255, n]).unwrap();
        assert_eq!(
            sites(),
            json!([
                {"input":"x.bin","file":"src/lib.rs","line":3,"kind":"include_bytes"},
                {"input":"x.bin","file":"src/lib.rs","line":5,"kind":"include_bytes"}
            ])
        );
        fs::write(&input, [255, 0]).unwrap();
        assert_eq!(sites(), json!([]));
    }
    #[cfg(unix)]
    {
        fs::rename(&input, dir.path().join("outside")).unwrap();
        std::os::unix::fs::symlink("../outside", &input).unwrap();
        fs::write(dir.path().join("outside"), [42]).unwrap();
        assert_eq!(sites(), json!([]));
    }
}
