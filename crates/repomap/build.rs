#![forbid(unsafe_code)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const SX_REL: &str = "src/cli_policy/cli_policy.sx";
const ARCHIVE_REL: &str = "src/cli_policy/native/libcli_policy.a";
const ABI_REL: &str = "src/cli_policy/native/libcli_policy.rs.abi";
const LOCK_REL: &str = "src/cli_policy/cli_policy.lock";
const PROOF_MARKER: &str = "proved=16, tv=8/8(structural=0)";

fn main() {
    println!("cargo::rerun-if-changed={SX_REL}");
    println!("cargo::rerun-if-changed={ARCHIVE_REL}");
    println!("cargo::rerun-if-changed={ABI_REL}");
    println!("cargo::rerun-if-changed={LOCK_REL}");
    println!("cargo::rerun-if-env-changed=SILEXC");

    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let sx_path = manifest.join(SX_REL);
    let archive_path = manifest.join(ARCHIVE_REL);
    let abi_path = manifest.join(ABI_REL);
    let lock_path = manifest.join(LOCK_REL);

    verify_lock(&sx_path, &archive_path, &abi_path, &lock_path);

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if let Some(silexc) = env::var_os("SILEXC") {
        if target_os == "linux" && target_arch == "x86_64" {
            reprove_with_silexc(Path::new(&silexc), &sx_path, &archive_path, &abi_path, &out_dir);
        }
    }

    let sx_src = fs::read_to_string(&sx_path).expect("read cli_policy.sx");
    let generated = emit_safe_rust(&sx_src);
    fs::write(out_dir.join("cli_policy_gen.rs"), generated).expect("write cli_policy_gen.rs");
}

fn verify_lock(sx_path: &Path, archive_path: &Path, abi_path: &Path, lock_path: &Path) {
    let lock = fs::read_to_string(lock_path).expect("read cli_policy.lock");
    let mut entries = Vec::new();
    for line in lock.lines().filter(|l| !l.trim().is_empty()) {
        let mut parts = line.split_whitespace();
        let digest = parts.next().expect("lock sha256");
        let name = parts.next().expect("lock path");
        assert!(parts.next().is_none(), "unexpected lock field in: {line}");
        entries.push((name, digest));
    }
    assert_eq!(entries.len(), 3, "expected 3 entries in cli_policy.lock");
    let files = [("cli_policy.sx", sx_path), ("native/libcli_policy.a", archive_path), ("native/libcli_policy.rs.abi", abi_path)];
    for (name, path) in files {
        let expected = entries.iter().find(|(k, _)| *k == name).unwrap_or_else(|| panic!("missing lock entry for {name}")).1;
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let actual = sha256_hex(&bytes);
        assert_eq!(actual, expected, "SHA-256 mismatch for {name}: expected {expected}, got {actual}");
    }
}

fn reprove_with_silexc(silexc: &Path, sx_path: &Path, archive_path: &Path, abi_path: &Path, out_dir: &Path) {
    let built_archive = out_dir.join("libcli_policy.a");
    let out = Command::new(silexc)
        .arg("build")
        .arg(sx_path)
        .args(["--target", "x86_64-linux", "--emit", "staticlib", "--prove", "--tv", "-o"])
        .arg(&built_archive)
        .output()
        .expect("run SILEXC build");
    assert!(
        out.status.success(),
        "SILEXC build failed: {}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let combined = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(combined.contains(PROOF_MARKER), "missing proof marker {PROOF_MARKER} in silexc output: {combined}");
    let expected_a = fs::read(archive_path).expect("read locked libcli_policy.a");
    let actual_a = fs::read(&built_archive).expect("read rebuilt libcli_policy.a");
    assert_eq!(actual_a, expected_a, "rebuilt libcli_policy.a differs from locked archive");

    let shim = Command::new(silexc).arg("emit-rust-shim").arg(sx_path).output().expect("run SILEXC emit-rust-shim");
    assert!(shim.status.success(), "SILEXC emit-rust-shim failed: {}", String::from_utf8_lossy(&shim.stderr));
    let expected_abi = fs::read(abi_path).expect("read locked libcli_policy.rs.abi");
    assert_eq!(shim.stdout, expected_abi, "regenerated libcli_policy.rs.abi differs from locked shim");
}

fn emit_safe_rust(sx_src: &str) -> String {
    let mut out = String::from(
        "// Generated from src/cli_policy/cli_policy.sx by build.rs.\n\
         // Do not edit by hand; update the proved .sx source and lockfile.\n\n",
    );
    for line in sx_src.lines() {
        let trimmed = line.trim_start();
        if trimmed == "#[export_c]" || trimmed == "#[total]" || trimmed.starts_with("requires {") || trimmed.starts_with("ensures {") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("pub fn ") {
            out.push_str("pub(crate) const fn ");
            out.push_str(rest);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

// Pure-std FIPS 180-4 SHA-256 (zero build dependencies).
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
    0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
    0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
    0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
    0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
    0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity((data.len() + 72) & !63);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        write!(hex, "{word:08x}").unwrap();
    }
    hex
}
