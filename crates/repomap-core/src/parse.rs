//! Per-file extraction: tree-sitter definitions, calls, imports and heritage
//! references, plus BM25 chunks. The output is cached per file.

use crate::lang::Lang;
use crate::tokenize::chunk_terms;
use mcp_kit::embed::Vec8;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Parser, QueryCursor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Function,
    Method,
    Class,
    Struct,
    Interface,
    Trait,
    Enum,
    Type,
    Module,
    Macro,
}

impl Kind {
    pub fn from_capture(s: &str) -> Option<Kind> {
        Some(match s {
            "function" => Kind::Function,
            "method" => Kind::Method,
            "class" => Kind::Class,
            "struct" => Kind::Struct,
            "interface" => Kind::Interface,
            "trait" => Kind::Trait,
            "enum" => Kind::Enum,
            "type" => Kind::Type,
            "module" => Kind::Module,
            "macro" => Kind::Macro,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Function => "function",
            Kind::Method => "method",
            Kind::Class => "class",
            Kind::Struct => "struct",
            Kind::Interface => "interface",
            Kind::Trait => "trait",
            Kind::Enum => "enum",
            Kind::Type => "type",
            Kind::Module => "module",
            Kind::Macro => "macro",
        }
    }
    pub fn is_container(self) -> bool {
        matches!(self, Kind::Class | Kind::Struct | Kind::Interface | Kind::Trait | Kind::Enum | Kind::Module)
    }
    pub fn is_callable(self) -> bool {
        matches!(self, Kind::Function | Kind::Method | Kind::Macro)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolFact {
    pub arity: Option<usize>,
    pub bytes: std::ops::Range<usize>,
    pub name: String,
    pub kind: Kind,
    /// 1-based inclusive line range of the whole definition.
    pub start: u32,
    pub end: u32,
    /// Owning type or container name (class, impl type, Go receiver).
    pub owner: Option<String>,
    /// Index of the enclosing symbol in the same file.
    pub parent: Option<u32>,
    /// First line of the definition, trimmed.
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallFact {
    /// A simple, explicitly typed receiver parameter at its first use.
    pub receiver_type: Option<Box<str>>,
    pub arity: Option<usize>,
    pub name: String,
    pub line: u32,
    /// Enclosing symbol index in the same file (None = top level).
    pub from: Option<u32>,
    /// true for heritage references (extends / implements).
    pub heritage: bool,
    /// Receiver or qualifier for member / scoped calls (`this`, `Foo`, `pkg`).
    pub qual: Option<String>,
    /// true for `obj.m()` / `Type::f()` style calls.
    pub member: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chunk {
    pub start: u32,
    pub end: u32,
    pub symbol: Option<u32>,
    /// (term, frequency), terms sorted.
    /// Distinct terms, space-separated and sorted (one allocation per chunk).
    pub terms: String,
    /// Frequency of each term in `terms`, same order.
    pub tfs: Vec<u16>,
    pub len: u32,
    /// Embedding of the chunk when the model is installed.
    pub vec: Option<Vec8>,
}

/// One entry per call with lexical evidence. A shadowed call has no import.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallBinding {
    pub call: u32,
    pub import: Option<u32>,
    pub rename: Option<Box<str>>,
    /// Python from-import that could alternatively denote a class.
    pub submodule: bool,
}

/// A sorted ES module export. `*` forwards named exports from an import slot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportFact {
    pub name: Box<str>,
    pub original: Option<Box<str>>,
    pub import: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileFacts {
    pub(crate) sites: sites::Sites,
    pub(crate) go: Option<Box<go::Methods>>,
    pub digest: [u8; 32],
    pub blob: String,
    pub valid_syntax: bool,
    pub contracts: Vec<crate::contracts::Contract>,
    pub lang: Option<Lang>,
    pub lines: u32,
    pub symbols: Vec<SymbolFact>,
    pub calls: Vec<CallFact>,
    pub bindings: Vec<CallBinding>,
    pub reexports: Vec<ExportFact>,
    pub imports: Vec<String>,
    pub chunks: Vec<Chunk>,
}

mod buffer;
pub(crate) use buffer::BufferTree;
pub(crate) mod sites;

enum Mode<'a> {
    Full,
    Graph(Option<&'a BufferTree>),
    Oracle(&'a mut Vec<(String, String)>),
}

thread_local! {
    static PARSERS: RefCell<HashMap<Lang, Parser>> = RefCell::new(HashMap::new());
}

const MAX_CHUNK_LINES: u32 = 150;
const WINDOW: u32 = 60;

pub fn extract(path: &str, lang: Option<Lang>, src: &str) -> FileFacts {
    let line_starts = line_starts(src);
    let mut facts = structure(path, lang, src, &line_starts);
    use sha1::Digest;
    let blob = sha1::Sha1::new()
        .chain_update(format!("blob {}\0", src.len()))
        .chain_update(src)
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    facts.blob = blob;
    facts.digest = crate::surgery::digest(src);
    facts.chunks = chunks::build_chunks(path, src, &line_starts, &facts.symbols);
    facts
}

/// Live buffers need the same syntax and bindings, not persisted digests or chunk embeddings.
pub(crate) fn structure(path: &str, lang: Option<Lang>, src: &str, line_starts: &[usize]) -> FileFacts {
    let mut facts = FileFacts { lang, lines: line_starts.len() as u32, ..Default::default() };
    definitions(lang, src, line_starts, &mut facts, Mode::Full);
    if lang.is_some() || path.ends_with(".sql") {
        facts.contracts = crate::contracts::extract(path, src);
    }
    facts
}

// A held graph edit does not produce search chunks, site maps, contracts or a
// cache record. Keep the actual definition and binding passes identical.
pub(crate) fn graph_facts(lang: Option<Lang>, src: &str, buffer: Option<&BufferTree>) -> FileFacts {
    let starts = line_starts(src);
    let mut facts = FileFacts { lang, lines: starts.len() as u32, ..Default::default() };
    definitions(lang, src, &starts, &mut facts, Mode::Graph(buffer));
    facts
}

fn definitions(lang: Option<Lang>, src: &str, line_starts: &[usize], facts: &mut FileFacts, mode: Mode<'_>) {
    if let Some(lang) = lang {
        if lang == Lang::Kotlin {
            // Same lines, so symbol lines stay correct; see `kotlin_semicolons`.
            let fixed = kotlin_semicolons(src);
            syntax::parse_code(lang, &fixed, &line_starts_of(&fixed, line_starts, src), facts, mode);
        } else {
            syntax::parse_code(lang, src, line_starts, facts, mode);
        }
    }
}

/// Workaround for tree-sitter-kotlin 1.1.0 (upstream PRs #11 and #13 are not
/// merged): a class body closed on the same line, such as
/// `class P { val a = 1 }`, followed later by `object …`, turns the file into
/// an ERROR node and its symbols are lost. A `;` before such a `}` is valid
/// Kotlin and avoids it. No newline is added, so every line number holds.
/// Strings, characters and comments are left alone.
pub(crate) fn kotlin_semicolons(src: &str) -> std::borrow::Cow<'_, str> {
    let b = src.as_bytes();
    let mut out: Option<String> = None;
    let mut last = 0; // bytes of `src` already copied to `out`
    let mut prev: u8 = b'\n'; // last code byte that is not a space or tab
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let mut depth = 0;
                while i < b.len() {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                        depth += 1;
                        i += 2;
                    } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                continue;
            }
            b'"' => {
                let raw = b.get(i + 1) == Some(&b'"') && b.get(i + 2) == Some(&b'"');
                i += if raw { 3 } else { 1 };
                while i < b.len() {
                    if raw && b[i] == b'"' && b.get(i + 1) == Some(&b'"') && b.get(i + 2) == Some(&b'"') {
                        i += 3;
                        while i < b.len() && b[i] == b'"' {
                            i += 1;
                        }
                        break;
                    }
                    if !raw && b[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if !raw && (b[i] == b'"' || b[i] == b'\n') {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                prev = b'"';
                continue;
            }
            b'\'' => {
                i += 1;
                while i < b.len() && b[i] != b'\'' && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
                prev = b'\'';
                continue;
            }
            b'}' if !matches!(prev, b'\n' | b'{' | b';' | b',') => {
                let o = out.get_or_insert_with(|| String::with_capacity(src.len() + 64));
                o.push_str(&src[last..i]);
                o.push(';');
                last = i;
            }
            _ => {}
        }
        if c != b' ' && c != b'\t' && c != b'\r' {
            prev = c;
        }
        i += 1;
    }
    match out {
        Some(mut o) => {
            o.push_str(&src[last..]);
            std::borrow::Cow::Owned(o)
        }
        None => std::borrow::Cow::Borrowed(src),
    }
}

/// Line starts of `fixed`, reusing `starts` when nothing changed.
fn line_starts_of(fixed: &str, starts: &[usize], src: &str) -> Vec<usize> {
    if fixed.len() == src.len() {
        starts.to_vec()
    } else {
        line_starts(fixed)
    }
}

pub(crate) fn line_starts(src: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (i, b) in src.bytes().enumerate() {
        if b == b'\n' && i + 1 < src.len() {
            starts.push(i + 1);
        }
    }
    starts
}

fn line_of(line_starts: &[usize], byte: usize) -> u32 {
    match line_starts.binary_search(&byte) {
        Ok(i) => i as u32 + 1,
        Err(i) => i as u32,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn kotlin_one_line_bodies_keep_their_symbols() {
        let src = "class Point(val x: Int) { fun norm(): Int = x }\n\nobject Registry { fun lookup(name: String): String = \"}\" }\n// a } comment\nclass After {\n    fun later(): Int = 1\n}\n";
        assert_eq!(
            kotlin_semicolons(src),
            "class Point(val x: Int) { fun norm(): Int = x ;}\n\nobject Registry { fun lookup(name: String): String = \"}\" ;}\n// a } comment\nclass After {\n    fun later(): Int = 1\n}\n"
        );
        let f = extract("A.kt", Some(Lang::Kotlin), src);
        let names: Vec<(&str, u32)> = f.symbols.iter().map(|s| (s.name.as_str(), s.start)).collect();
        for want in [("Point", 1), ("norm", 1), ("Registry", 3), ("lookup", 3), ("After", 5), ("later", 6)] {
            assert!(names.contains(&want), "{want:?} missing from {names:?}");
        }
    }

    use super::*;

    fn names(f: &FileFacts) -> Vec<String> {
        f.symbols
            .iter()
            .map(|s| match &s.owner {
                Some(o) => format!("{}:{}.{}", s.kind.as_str(), o, s.name),
                None => format!("{}:{}", s.kind.as_str(), s.name),
            })
            .collect()
    }

    #[test]
    fn typescript() {
        let src = r#"import { a } from './a';
export class Foo extends Base implements Bar {
  run(x: number) { return helper(x); }
  private go = () => this.run(1);
}
export function helper(n: number) { return new Foo(); }
export const arrow = (y) => helper(y);
interface Bar { run(x: number): number }
type Alias = string;
"#;
        let f = extract("src/x.ts", Some(Lang::TypeScript), src);
        let n = names(&f);
        assert!(n.contains(&"class:Foo".into()), "{n:?}");
        assert!(n.contains(&"method:Foo.run".into()), "{n:?}");
        assert!(n.contains(&"method:Foo.go".into()), "{n:?}");
        assert!(n.contains(&"function:helper".into()), "{n:?}");
        assert!(n.contains(&"function:arrow".into()), "{n:?}");
        assert!(n.contains(&"interface:Bar".into()), "{n:?}");
        assert!(n.contains(&"type:Alias".into()), "{n:?}");
        assert_eq!(f.imports, vec!["./a".to_string()]);
        let run = f.symbols.iter().position(|s| s.name == "run").unwrap() as u32;
        assert!(f.calls.iter().any(|c| c.name == "helper" && c.from == Some(run)));
        assert!(f.calls.iter().any(|c| c.name == "Base" && c.heritage));
        assert!(!f.chunks.is_empty());
    }

    #[test]
    fn python() {
        let src = "from .models import User\nimport os.path\n\nclass Service(Base):\n    def get(self, id):\n        return fetch(id)\n\ndef fetch(id):\n    return User(id)\n";
        let f = extract("app/service.py", Some(Lang::Python), src);
        let n = names(&f);
        assert!(n.contains(&"class:Service".into()), "{n:?}");
        assert!(n.contains(&"method:Service.get".into()), "{n:?}");
        assert!(n.contains(&"function:fetch".into()), "{n:?}");
        assert!(f.imports.contains(&".models".to_string()), "{:?}", f.imports);
        assert!(f.imports.contains(&".models.User".to_string()), "{:?}", f.imports);
        assert!(f.imports.contains(&"os.path".to_string()));
    }

    #[test]
    fn rust_impl_owner() {
        let src = "use crate::a::b;\nmod util;\nstruct S;\nimpl Display for S {\n    fn fmt(&self) { helper(); }\n}\nfn helper() {}\n";
        let f = extract("src/lib.rs", Some(Lang::Rust), src);
        let n = names(&f);
        assert!(n.contains(&"method:S.fmt".into()), "{n:?}");
        assert!(n.contains(&"function:helper".into()), "{n:?}");
        assert!(f.imports.contains(&"mod:util".to_string()), "{:?}", f.imports);
        assert!(f.imports.contains(&"crate::a::b".to_string()), "{:?}", f.imports);
        assert!(f.calls.iter().any(|c| c.name == "Display" && c.heritage));
    }

    #[test]
    fn go_receiver() {
        let src =
            "package x\nimport \"fmt\"\ntype Server struct{}\nfunc (s *Server) Start() { fmt.Println(\"hi\"); run() }\nfunc run() {}\n";
        let f = extract("x.go", Some(Lang::Go), src);
        let n = names(&f);
        assert!(n.contains(&"method:Server.Start".into()), "{n:?}");
        assert!(n.contains(&"struct:Server".into()), "{n:?}");
        assert_eq!(f.imports, vec!["fmt".to_string()]);
    }

    #[test]
    fn cpp_declarators_and_scopes() {
        let src = r#"
class Dialog {
    Dialog* self() { return this; }
    const int& size() const override { return n; }
    ~Dialog() {}
    Dialog& operator=(const Dialog&) { return *this; }
};
app::Panel::Panel() {}
app::Panel::~Panel() {}
bool app::Panel::operator==(const Panel&) const { return true; }
int app::Panel::operator()() { return 0; }
const char* app::Panel::id() const { return "d"; }
int& app::Panel::count() { return n; }
void ::a::b::c::Panel::Row::refresh() noexcept {}
Panel** a::b::c::d::e::Panel::get() { return nullptr; }
Panel&& a::b::c::Panel::take() && { return std::move(*this); }
template<class T> auto app::Box<T>::value() const -> T { return v; }
int (*app::Panel::callback())(int) { return nullptr; }
int& counter() { static int c; return c; }
int* pointer() { return nullptr; }
void prototype(int arg);
"#;
        let f = extract("dialog.cpp", Some(Lang::Cpp), src);
        assert_eq!(
            names(&f),
            [
                "class:Dialog",
                "method:Dialog.self",
                "method:Dialog.size",
                "method:Dialog.~Dialog",
                "method:Dialog.operator=",
                "method:Panel.Panel",
                "method:Panel.~Panel",
                "method:Panel.operator==",
                "method:Panel.operator()",
                "method:Panel.id",
                "method:Panel.count",
                "method:Row.refresh",
                "method:Panel.get",
                "method:Panel.take",
                "method:Box.value",
                "method:Panel.callback",
                "function:counter",
                "function:pointer",
            ]
        );
    }

    #[test]
    fn other_languages_extract_something() {
        let cases = [
            ("A.java", Lang::Java, "import a.b.C;\nclass A extends B { void run() { go(); } }"),
            ("a.c", Lang::C, "#include \"a.h\"\nint main(void) { run(); return 0; }"),
            ("a.cpp", Lang::Cpp, "#include <vector>\nclass A {}; void A::run() { go(); }"),
            ("a.cs", Lang::CSharp, "using System.IO;\nclass A : B { void Run() { Go(); } }"),
            ("a.rb", Lang::Ruby, "require 'x'\nclass A < B\n  def run\n    go(1)\n  end\nend\n"),
            ("a.php", Lang::Php, "<?php\nuse App\\Models\\User;\nclass A extends B { function run() { go(); } }"),
            ("a.kt", Lang::Kotlin, "import a.b.C\n\nclass A(val r: R) : B() {\n    fun run() {\n        r.go()\n        help()\n    }\n}\n\nfun help() = println(1)\n"),
            ("a.swift", Lang::Swift, "import Foundation\nclass A: B {\n    func run() { r.go(); help() }\n}\nfunc help() { print(1) }\n"),
            ("a.js", Lang::JavaScript, "const x = require('./x');\nclass A extends B { run() { go(); } }\n"),
        ];
        for (path, lang, src) in cases {
            let f = extract(path, Some(lang), src);
            assert!(!f.symbols.is_empty(), "{path}: no symbols");
            assert!(!f.calls.is_empty(), "{path}: no calls");
            assert!(!f.imports.is_empty(), "{path}: no imports");
        }
    }
}

pub(crate) mod arity;
mod bindings;
mod go;
mod go_receiver;
mod receiver;
mod reexports;
mod syntax;
pub(crate) use syntax::oracle_facts;
mod chunks;
