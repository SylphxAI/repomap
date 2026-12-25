//! Zero-allocation `git_blob` hashing and 8-byte SWAR newline indexing.

#![forbid(unsafe_code)]

use sha1::Digest;

const HEX: &[u8; 16] = b"0123456789abcdef";

pub(crate) fn git_blob(src: &str) -> String {
    let mut blob = sha1::Sha1::new();
    let mut hdr = [0u8; 32];
    let mut digits = [0u8; 20];
    let mut len = src.len();
    let mut pos = digits.len();
    if len == 0 {
        pos -= 1;
        digits[pos] = b'0';
    } else {
        while len > 0 {
            pos -= 1;
            digits[pos] = b'0' + (len % 10) as u8;
            len /= 10;
        }
    }
    let dlen = digits.len() - pos;
    hdr[..5].copy_from_slice(b"blob ");
    hdr[5..5 + dlen].copy_from_slice(&digits[pos..]);
    hdr[5 + dlen] = 0;
    blob.update(&hdr[..6 + dlen]);
    blob.update(src.as_bytes());
    let digest = blob.finalize();
    let mut out = [0u8; 40];
    for (i, &b) in digest.iter().enumerate() {
        out[i * 2] = HEX[(b >> 4) as usize];
        out[i * 2 + 1] = HEX[(b & 0xf) as usize];
    }
    String::from_utf8(out.to_vec()).expect("ASCII hex")
}

pub(crate) fn line_starts(src: &str) -> Vec<usize> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut starts = Vec::with_capacity((len / 32).max(1) + 1);
    starts.push(0);
    let (chunks, rem) = bytes.as_chunks::<8>();
    const NL: u64 = 0x0a0a_0a0a_0a0a_0a0a;
    const LO: u64 = 0x0101_0101_0101_0101;
    const HI: u64 = 0x8080_8080_8080_8080;
    for (ci, chunk) in chunks.iter().enumerate() {
        let x = u64::from_le_bytes(*chunk) ^ NL;
        let mut m = x.wrapping_sub(LO) & !x & HI;
        let base = ci * 8 + 1;
        while m != 0 {
            let pos = base + (m.trailing_zeros() >> 3) as usize;
            if pos < len {
                starts.push(pos);
            }
            m &= m - 1;
        }
    }
    let tail_base = chunks.len() * 8;
    for (j, &b) in rem.iter().enumerate() {
        if b == b'\n' && tail_base + j + 1 < len {
            starts.push(tail_base + j + 1);
        }
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swar_line_starts_and_git_blob_match_reference() {
        let ref_lines = |src: &str| {
            let mut starts = vec![0];
            for (i, b) in src.bytes().enumerate() {
                if b == b'\n' && i + 1 < src.len() {
                    starts.push(i + 1);
                }
            }
            starts
        };
        let ref_blob = |src: &str| {
            let mut blob = sha1::Sha1::new();
            blob.update(format!("blob {}\0", src.len()));
            blob.update(src);
            blob.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        let mut cases = vec!["".to_string(), "\n".into(), "\n\n".into(), "a\n".into(), "abc\r\nxyz".into(), "é🦀\nline2\n".into()];
        for n in 0..=20 {
            cases.push(format!("{}x\n{}y", "a".repeat(n), "b".repeat(n)));
            cases.push("\n".repeat(n));
        }
        for s in &cases {
            assert_eq!(line_starts(s), ref_lines(s), "line_starts mismatch for {s:?}");
            assert_eq!(git_blob(s), ref_blob(s), "git_blob mismatch for {s:?}");
        }
    }
}
