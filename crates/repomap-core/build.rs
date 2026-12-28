//! One source: use the proved static library on its target, or the same
//! unsigned, loop-free expressions verbatim on other Rust targets.
#![forbid(unsafe_code)]

use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf, process::Command};

const SOURCES: [&str; 4] = ["src/graph/kernels.sx", "src/graph/resolve.sx", "src/index/selection.sx", "src/query/ranking.sx"];
const LIBRARY: &str = "librepomap_graph.a";
const SHIM: &str = "librepomap_graph.rs";

fn verify(compiler: PathBuf, out: &std::path::Path, source: &str) {
    let input = out.join("graph.sx");
    fs::write(&input, source).unwrap();
    println!("cargo:rerun-if-changed={}", compiler.display());
    let run = Command::new(&compiler)
        .arg("build")
        .arg(&input)
        .args(["--target", "x86_64-linux", "--emit", "staticlib", "--prove", "--tv", "--cas-dir"])
        .arg(out.join("cas"))
        .arg("-o")
        .arg(out.join(LIBRARY))
        .output()
        .expect("run silexc");
    let log = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    assert!(run.status.success() && log.contains("proved=191, tv=22/22(structural=0)"), "{log}");
    println!("cargo:warning={log}");
    let shim = Command::new(compiler).arg("emit-rust-shim").arg(&input).arg("repomap_graph").output().unwrap();
    assert!(shim.status.success() && shim.stdout == fs::read(out.join(SHIM)).unwrap(), "Silex ABI mismatch");
}

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-env-changed=SILEXC");
    println!("cargo:rerun-if-changed=graph.lock");
    let mut lock = String::new();
    for path in SOURCES.map(String::from).into_iter().chain([format!("native/{LIBRARY}"), format!("native/{SHIM}")]) {
        println!("cargo:rerun-if-changed={path}");
        lock.push_str(&format!("{:x}  {path}\n", Sha256::digest(fs::read(&path).unwrap())));
    }
    assert_eq!(lock, include_str!("graph.lock").replace("\r\n", "\n"), "regenerate the graph with silexc");
    let source = SOURCES.map(|path| fs::read_to_string(path).unwrap().replace("\r\n", "\n")).concat();
    let native = env::var("TARGET").unwrap() == "x86_64-unknown-linux-gnu";
    if let Some(compiler) = env::var_os("SILEXC") {
        assert!(native, "graph TV requires x86_64 Linux GNU");
        verify(compiler.into(), &out, &source);
        for file in [LIBRARY, SHIM] {
            assert!(fs::read(out.join(file)).unwrap() == fs::read(format!("native/{file}")).unwrap(), "{file} drift");
        }
    } else if native {
        for file in [LIBRARY, SHIM] {
            fs::copy(format!("native/{file}"), out.join(file)).unwrap();
        }
    }
    let mut code = String::new();
    if native {
        println!("cargo:rustc-link-search=native={}", out.display());
        code.push_str("mod abi { include!(\"librepomap_graph.rs\"); }\n");
    }
    wrappers(&mut code, &source, "repomap_graph_", "abi", native);
    const BINDING: &str = "src/query/fixtures/binding.sx";
    println!("cargo:rerun-if-changed={BINDING}");
    let compiler = env::var_os("SILEXC");
    if let Some(ref compiler) = compiler {
        let run = Command::new(compiler)
            .args(["build", BINDING, "--target", "x86_64-linux", "--emit", "staticlib", "--prove", "--tv", "--cas-dir"])
            .arg(out.join("binding-cas"))
            .arg("-o")
            .arg(out.join("librepomap_binding.a"))
            .output()
            .unwrap();
        let log = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
        assert!(run.status.success() && log.contains("tv=2/2(structural=0)"), "{log}");
        let shim = Command::new(compiler).args(["emit-rust-shim", BINDING, "repomap_binding"]).output().unwrap();
        assert!(shim.status.success());
        fs::write(out.join("binding.rs"), shim.stdout).unwrap();
        code.push_str("mod binding { include!(\"binding.rs\"); }\n");
    }
    let binding = fs::read_to_string(BINDING).unwrap().replace("\r\n", "\n");
    wrappers(&mut code, &binding, "", "binding", compiler.is_some());
    fs::write(out.join("kernels.rs"), code).unwrap();
    build_policy(&out, native);
}

const POLICY_SRC: &str = "src/score/kernels.sx";
const POLICY_LIB: &str = "librepomap_policy.a";
const POLICY_SHIM: &str = "librepomap_policy.rs";

fn build_policy(out: &std::path::Path, native: bool) {
    println!("cargo:rerun-if-changed=policy.lock");
    let mut lock = String::new();
    for path in [POLICY_SRC.to_owned(), format!("native/{POLICY_LIB}"), format!("native/{POLICY_SHIM}")] {
        println!("cargo:rerun-if-changed={path}");
        lock.push_str(&format!("{:x}  {path}\n", Sha256::digest(fs::read(&path).unwrap())));
    }
    assert_eq!(lock, include_str!("policy.lock").replace("\r\n", "\n"), "regenerate policy kernels with silexc");
    if native {
        for file in [POLICY_LIB, POLICY_SHIM] {
            fs::copy(format!("native/{file}"), out.join(file)).unwrap();
        }
        if let Some(compiler) = env::var_os("SILEXC") {
            let run = Command::new(&compiler)
                .args(["build", POLICY_SRC, "--target", "x86_64-linux", "--emit", "staticlib", "--prove", "--tv", "--cas-dir"])
                .arg(out.join("policy-cas"))
                .arg("-o")
                .arg(out.join("check_policy.a"))
                .output()
                .expect("run silexc on policy");
            let log = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
            assert!(run.status.success() && log.contains("proved=19, tv=5/5(structural=0)"), "{log}");
            assert!(
                fs::read(out.join("check_policy.a")).unwrap() == fs::read(format!("native/{POLICY_LIB}")).unwrap(),
                "{POLICY_LIB} drift"
            );
        }
    }
}

fn wrappers(code: &mut String, source: &str, prefix: &str, module: &str, native: bool) {
    for function in source.split(&format!("\nfn {prefix}")).skip(1) {
        let (header, body) = function.split_once("\n{\n").unwrap();
        let signature = header.lines().next().unwrap();
        let (name, args) = signature.split_once('(').unwrap();
        let params = args.strip_suffix(") -> u64").unwrap();
        let names = params.split(", ").map(|p| p.strip_suffix(": u64").unwrap()).collect::<Vec<_>>();
        code.push_str(&format!("#[inline]\npub(super) fn {signature} {{\n"));
        if name == "damp_bits" {
            code.push_str("assert!((16777216..2139095040).contains(&bits) && product < 281474976710656);\n");
        } else {
            assert!(!header.contains("requires"), "unexpected ABI precondition");
        }
        if native {
            // SAFETY: pinned SysV shim and archive, u64 scalars only, no pointers,
            // total functions with the sole requires clause checked above.
            let args = names.join(", ");
            code.push_str(&format!("unsafe {{ {module}::{prefix}{name}({args}) }} }}\n"));
        } else {
            code.push_str(body.split_once("\n}").unwrap().0);
            code.push_str("\n}\n");
        }
    }
}
