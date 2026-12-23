//! Minimal read-only projection of https://github.com/scip-code/scip/blob/main/scip.proto.
//! Read one top-level field at a time. Skip external symbol information.
use anyhow::{ensure, Result};
use prost::Message;
use std::io::{BufRead, Read};

#[derive(Message)]
pub(super) struct Document {
    #[prost(string, tag = "1")]
    pub path: String,
    #[prost(message, repeated, tag = "2")]
    pub occurrences: Vec<Occurrence>,
    #[prost(string, tag = "5")]
    pub text: String,
    #[prost(int32, tag = "6")]
    pub encoding: i32,
}

#[derive(Message)]
pub(super) struct Occurrence {
    #[prost(int32, repeated, tag = "1")]
    pub legacy: Vec<i32>,
    #[prost(string, tag = "2")]
    pub symbol: String,
    #[prost(int32, tag = "3")]
    pub roles: i32,
    #[prost(oneof = "Typed", tags = "8, 9")]
    pub typed: Option<Typed>,
}

#[derive(prost::Oneof)]
pub(super) enum Typed {
    #[prost(message, tag = "8")]
    Single(Single),
    #[prost(message, tag = "9")]
    Multi(Multi),
}

#[derive(Message)]
pub(super) struct Single {
    #[prost(int32, tag = "1")]
    pub line: i32,
    #[prost(int32, tag = "2")]
    pub start: i32,
    #[prost(int32, tag = "3")]
    pub end: i32,
}

#[derive(Message)]
pub(super) struct Multi {
    #[prost(int32, tag = "1")]
    pub line: i32,
    #[prost(int32, tag = "2")]
    pub start: i32,
    #[prost(int32, tag = "3")]
    pub end_line: i32,
    #[prost(int32, tag = "4")]
    pub end: i32,
}

impl Occurrence {
    /// One-based line and a nonempty, half-open column span in the document encoding.
    pub fn identifier(&self) -> Option<(u32, u32, u32)> {
        let (row, start, end) = match &self.typed {
            Some(Typed::Single(r)) => (r.line, r.start, r.end),
            Some(Typed::Multi(r)) if r.line == r.end_line => (r.line, r.start, r.end),
            Some(_) => return None,
            None => match *self.legacy.as_slice() {
                [r, s, e] => (r, s, e),
                [r, s, t, e] if r == t => (r, s, e),
                _ => return None,
            },
        };
        if row < 0 || start < 0 || start >= end {
            return None;
        }
        Some((row as u32 + 1, start as u32, end as u32))
    }
}

fn varint(src: &mut impl Read) -> Result<usize> {
    let mut buf = [0; 10];
    for i in 0..10 {
        src.read_exact(&mut buf[i..=i])?;
        if buf[i] < 128 {
            return Ok(prost::decode_length_delimiter(&buf[..=i])?);
        }
    }
    anyhow::bail!("invalid SCIP varint")
}

pub(super) fn documents(mut src: impl BufRead, mut accept: impl FnMut(Document) -> Result<()>) -> Result<()> {
    let mut buf = Vec::new();
    while !src.fill_buf()?.is_empty() {
        let key = varint(&mut src)?;
        ensure!(key >> 3 > 0 && key & 7 == 2, "unexpected SCIP field");
        let len = varint(&mut src)?;
        if key >> 3 == 2 {
            ensure!(len <= 64 << 20, "oversize SCIP document");
            buf.resize(len, 0);
            src.read_exact(&mut buf)?;
            accept(Document::decode(buf.as_slice())?)?;
        } else {
            let n = std::io::copy(&mut src.by_ref().take(len as u64), &mut std::io::sink())?;
            ensure!(n == len as u64, "incomplete SCIP field");
        }
    }
    Ok(())
}
