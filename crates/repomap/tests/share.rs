#![cfg(unix)]

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(10);

struct Process(Child);

impl Process {
    fn start(mode: &str, dir: &Path) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_repomap"));
        cmd.arg(mode).arg("--socket").arg(dir.join("mcp.sock"));
        if mode == "share" {
            cmd.arg("--root").arg(dir.join("repo"));
        }
        cmd.current_dir(dir)
            .env_remove("REPOMAP_LEGACY_TOOLS")
            .env("REPOMAP_CACHE_DIR", dir.join("cache"))
            .env("REPOMAP_EMBED", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        Self(cmd.spawn().unwrap())
    }

    fn wait(&mut self) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(start.elapsed() < TIMEOUT, "process {} did not exit", self.0.id());
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Client {
    process: Process,
    replies: Receiver<String>,
    id: u32,
}

impl Client {
    fn connect(dir: &Path) -> Self {
        let mut process = Process::start("mcp", dir);
        let stdout = process.0.stdout.take().unwrap();
        let (tx, replies) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = Self { process, replies, id: 0 };
        let init = json!({"protocolVersion":"2025-06-18", "capabilities":{}, "clientInfo":{"name":"test","version":"1"}});
        assert!(client.rpc("initialize", init)["capabilities"]["tools"].is_object());
        client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        client
    }

    fn send(&mut self, request: Value) {
        writeln!(self.process.0.stdin.as_mut().unwrap(), "{request}").unwrap();
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}));
        let end = Instant::now() + TIMEOUT;
        loop {
            let line = self
                .replies
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| panic!("{method}, request {}: {e}", self.id));
            let reply: Value = serde_json::from_str(&line).unwrap();
            if reply["id"] == self.id {
                assert!(reply["error"].is_null(), "{reply}");
                return reply["result"].clone();
            }
        }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name":name,"arguments":args}))
    }
}

#[test]
fn private_socket_serves_two_clients_and_enforces_one_root() {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let dir = tmp.path();
    let socket = dir.join("mcp.sock");
    fs::create_dir(dir.join("repo")).unwrap();
    fs::create_dir(dir.join("other")).unwrap();
    fs::write(dir.join("repo/main.py"), "def greet(): pass\n").unwrap();

    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!Process::start("share", dir).wait().success());
    assert!(!socket.exists());
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    let mut server = Process::start("share", dir);
    let start = Instant::now();
    while !socket.exists() {
        assert!(server.0.try_wait().unwrap().is_none(), "server exited before binding");
        assert!(start.elapsed() < TIMEOUT, "socket startup timed out");
        thread::sleep(Duration::from_millis(10));
    }

    let mut a = Client::connect(dir);
    let mut b = Client::connect(dir);
    for client in [&mut a, &mut b] {
        let list = client.rpc("tools/list", json!({}));
        let mut names: Vec<_> = list["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        names.sort_unstable();
        assert_eq!(names, ["context", "db", "impact", "map", "search", "trace"]);
        let result = client.call("map", json!({"format":"json"}));
        let map: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(map["root"], "repo");
        assert_eq!(map["code_files"], 1);
    }
    for args in [json!({"root":dir.join("other")}), json!({"workspace":[dir.join("other")]})] {
        assert_eq!(a.call("map", args)["isError"], true);
    }
    for args in [json!({"url":"sqlite::memory:"}), json!({"url_env":"TEST_SQLITE"})] {
        let result = a.call("db", args);
        assert_eq!(result["isError"], true);
        assert!(result["content"][0]["text"].as_str().unwrap().contains("shared mode"), "{result}");
    }
    drop(a.process.0.stdin.take());
    assert!(a.process.wait().success());
    assert_ne!(b.call("map", json!({}))["isError"], true);
    drop(b.process.0.stdin.take());
    assert!(b.process.wait().success());
    assert!(Command::new("kill").arg("-INT").arg(server.0.id().to_string()).status().unwrap().success());
    assert!(server.wait().success());
    assert!(!socket.exists());
}
