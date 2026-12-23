//! Local opt-in MCP sharing. One owner, one explicit repository and no TCP.
//! Each connection gets independent MCP session state over a shared Workspace.

use crate::{tools, workspace::Workspace, Args};
use anyhow::{bail, ensure, Context, Result};
use mcp_kit::server::{App, Call, Info};
use serde_json::Value;
use std::fs::File;
use std::io::{self, Write};
use std::net::Shutdown;
use std::os::fd::AsFd;
use std::os::unix::{fs::MetadataExt, net::UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::net::UnixListener;
use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::Semaphore;

const CLIENT_LIMIT: usize = 64;

#[derive(Clone)]
struct Pinned {
    ws: Arc<Workspace>,
    root: Arc<Path>,
}

impl Pinned {
    fn new(root: PathBuf) -> Self {
        Self { ws: Arc::new(Workspace::default()), root: root.into() }
    }

    fn accepts(&self, args: &Value) -> bool {
        // Most calls have only a query and a limit. Visit the supplied keys
        // once and still check every explicit root, including both aliases.
        args.as_object().is_none_or(|params| {
            params.iter().all(|(key, value)| match key.as_str() {
                "root" | "repo_root" => {
                    value.as_str().is_some_and(|s| Path::new(s).canonicalize().is_ok_and(|r| r.as_path() == self.root.as_ref()))
                }
                "workspace" | "roots" | "repos" | "url" | "url_env" => false,
                _ => true,
            })
        })
    }
}

impl App for Pinned {
    fn info(&self) -> Info {
        Info {
            name: "repomap".into(),
            title: "repomap".into(),
            version: crate::VERSION.into(),
            website: "https://sylphxai.github.io/repomap/".into(),
            instructions: format!(
                "This session only serves {}. Live database access is disabled. {}",
                self.root.display(),
                crate::mcp::INSTRUCTIONS
            ),
        }
    }

    fn tools(&self) -> Vec<Value> {
        let mut defs = tools::definitions(false);
        for def in &mut defs {
            if let Some(props) = def["inputSchema"]["properties"].as_object_mut() {
                for key in ["root", "workspace", "url", "url_env"] {
                    props.remove(key);
                }
            }
            if def["name"] == "db" {
                def["description"] = "Map the repository's database schema files and the code that queries them.".into();
            }
        }
        defs
    }

    fn call(&self, name: &str, args: &Value, _: &Call) -> Result<String, String> {
        if !self.accepts(args) {
            return Err("shared mode only accepts the pinned root and repository schemas".into());
        }
        // Never follow a workspace file or use roots supplied by an MCP client.
        let render = tools::SearchRender::mcp(args);
        let result = tools::call_root(&self.ws, name, args, &self.root, render)?;
        if render == tools::SearchRender::Json {
            serde_json::to_string_pretty(&result.json).map_err(|e| e.to_string())
        } else {
            Ok(result.text)
        }
    }
}

fn checked_path(socket: &Path) -> Result<PathBuf> {
    let name = socket.file_name().context("expected a socket filename")?;
    let dir = socket.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new(".")).canonicalize()?;
    let meta = dir.metadata()?;
    ensure!(
        meta.is_dir() && meta.uid() == rustix::process::geteuid().as_raw() && meta.mode() & 0o077 == 0,
        "use a private socket directory owned by this user (mode 0700)"
    );
    Ok(dir.join(name))
}

// Flush each available chunk before waiting for more input. A client can
// hold its pipe open indefinitely while waiting for a small JSON-RPC reply.
fn relay(mut input: impl io::Read, mut output: impl Write) -> io::Result<()> {
    let mut data = [0u8; 16 * 1024];
    loop {
        match input.read(&mut data) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                output.write_all(&data[..n])?;
                output.flush()?;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

fn bridge(socket: &Path) -> Result<()> {
    use std::os::unix::fs::FileTypeExt;
    let meta = socket.symlink_metadata()?;
    ensure!(
        meta.file_type().is_socket() && meta.uid() == rustix::process::geteuid().as_raw(),
        "expected a private socket owned by this user"
    );
    let reader = UnixStream::connect(socket)?;
    let mut writer = reader.try_clone()?;
    // The bridge owns stdio and never interprets MCP frames. Relay directly
    // through the descriptors, without stdout's line scans or buffering.
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    // A blocking stdin read cannot be cancelled. The process exits when the
    // server disconnects even if the agent still holds stdin open.
    std::thread::spawn(move || {
        let _ = relay(input, &mut writer);
        let _ = writer.shutdown(Shutdown::Write);
    });
    relay(reader, output)?;
    Ok(())
}

fn cleanup(path: &Path, original: &std::fs::Metadata) -> io::Result<()> {
    // A server can be restarted at the same path before this one exits.
    match path.symlink_metadata() {
        Ok(now) if (now.dev(), now.ino()) == (original.dev(), original.ino()) => std::fs::remove_file(path),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

async fn listen(path: &Path, root: PathBuf) -> Result<()> {
    let mut interrupted = signal(SignalKind::interrupt())?;
    let mut terminated = signal(SignalKind::terminate())?;
    let listener = UnixListener::bind(path).context("cannot bind shared socket, use an unused path")?;
    let original = path.symlink_metadata()?;
    let permits = Arc::new(Semaphore::new(CLIENT_LIMIT));
    eprintln!("Serving {} via {}", root.display(), path.display());
    let pinned = Pinned::new(root);
    let initial = pinned.clone();
    tokio::task::spawn_blocking(move || {
        repomap_core::semantic::ensure();
        if let Err(e) = initial.ws.get(&initial.root) {
            eprintln!("repomap: warmup failed: {e}");
        }
    });
    loop {
        tokio::select! {
            _ = interrupted.recv() => break,
            _ = terminated.recv() => break,
            accepted = listener.accept() => {
                let stream = match accepted {
                    Ok((s, _)) => s,
                    Err(e) => {
                        // Existing sessions should survive transient accept failures.
                        eprintln!("repomap: accept failed: {e}");
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        continue;
                    }
                };
                let Ok(permit) = permits.clone().try_acquire_owned() else {continue};
                if !stream.peer_cred().is_ok_and(|p| p.uid() == rustix::process::geteuid().as_raw()) {
                    continue;
                }
                let app = pinned.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let _ = mcp_kit::server::serve(app, stream.into_split()).await;
                });
            }
        }
    }
    drop(listener);
    Ok(cleanup(path, &original)?)
}

pub(crate) fn run(command: &str, args: &Args) -> Result<()> {
    let path = checked_path(Path::new(args.flag("socket").context("pass --socket FILE")?))?;
    let root = args.flag("root").or_else(|| args.flag("C"));
    if command == "mcp" {
        if root.is_some() {
            bail!("the server pins the repository, omit --root when using --socket");
        }
        return bridge(&path);
    }
    let root = Path::new(root.context("pass --root DIR")?).canonicalize()?;
    ensure!(root.is_dir() && root.parent().is_some(), "expected a repository directory");
    runtime()?.block_on(listen(&path, root))
}

fn runtime() -> io::Result<tokio::runtime::Runtime> {
    // On macOS keep socket readiness and the completion queue on the main
    // thread. The stdio bridges already require a process hop in each
    // direction. Avoid an extra handoff between socket workers.
    #[cfg(target_os = "macos")]
    let mut builder = tokio::runtime::Builder::new_current_thread();
    #[cfg(not(target_os = "macos"))]
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    #[cfg(not(target_os = "macos"))]
    builder.worker_threads(2);

    // mcp-kit executes tool calls via spawn_blocking on both runtimes.
    // Keep CPU work concurrent and leave room for a request during warmup.
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    builder.max_blocking_threads(cpus.clamp(2, CLIENT_LIMIT)).enable_all().build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_reuse_the_checkout_and_check_each_override() {
        use serde_json::json;
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let server = Pinned::new(root.clone());
        let client = server.clone();
        assert!(Arc::ptr_eq(&server.root, &client.root));
        assert!(Arc::ptr_eq(&server.ws, &client.ws));
        assert!(client.accepts(&json!({"query":"hello", "format":"json"})));
        assert!(client.accepts(&json!({"root":root, "repo_root":root.join(".")})));
        assert!(!client.accepts(&json!({"root":root, "repo_root":root.parent().unwrap()})));
        assert!(!client.accepts(&json!({"root":null})));
        for key in ["workspace", "roots", "repos", "url", "url_env"] {
            assert!(!client.accepts(&json!({(key):null})), "{key}");
        }
    }

    #[test]
    fn blocking_calls_can_overlap() {
        use std::sync::mpsc;
        let (a, rx_a) = mpsc::channel();
        let (b, rx_b) = mpsc::channel();
        let timeout = std::time::Duration::from_secs(5);
        runtime().unwrap().block_on(async move {
            let first = tokio::task::spawn_blocking(move || {
                a.send(()).unwrap();
                rx_b.recv_timeout(timeout).unwrap();
            });
            let second = tokio::task::spawn_blocking(move || {
                b.send(()).unwrap();
                rx_a.recv_timeout(timeout).unwrap();
            });
            first.await.unwrap();
            second.await.unwrap();
        });
    }

    #[test]
    fn relay_forwards_each_fragment_before_eof() {
        use std::io::Read;

        let (mut sender, input) = UnixStream::pair().unwrap();
        let (output, mut receiver) = UnixStream::pair().unwrap();
        receiver.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        let worker = std::thread::spawn(move || relay(input, io::BufWriter::new(output)));
        for fragment in [b"part".as_slice(), b"ial\nnext\n"] {
            sender.write_all(fragment).unwrap();
            let mut read = vec![0; fragment.len()];
            receiver.read_exact(&mut read).unwrap();
            assert_eq!(read, fragment);
        }
        sender.shutdown(Shutdown::Write).unwrap();
        worker.join().unwrap().unwrap();
        assert_eq!(receiver.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn cleanup_preserves_a_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("socket");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let original = socket.symlink_metadata().unwrap();
        std::fs::remove_file(&socket).unwrap();
        cleanup(&socket, &original).unwrap();
        std::fs::write(&socket, "new owner").unwrap();
        cleanup(&socket, &original).unwrap();
        assert_eq!(std::fs::read_to_string(&socket).unwrap(), "new owner");
    }
}
