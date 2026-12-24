//! Oracle-only grammars. Keep these out of the persisted Lang discriminants.
use crate::parse::{CallFact, FileFacts, Kind, SymbolFact};
use std::cell::RefCell;
use std::sync::OnceLock;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Language, Parser, Query, QueryCursor};

const LUA: &str = r#"
(function_declaration name: [
 (identifier) @name
 (dot_index_expression table: (_) @owner field: (identifier) @name)
 (method_index_expression table: (_) @owner method: (identifier) @name)
]) @def.function
(assignment_statement
 (variable_list . name: [(identifier) @name (dot_index_expression table: (_) @owner field: (identifier) @name)] .)
 (expression_list . value: (function_definition) .)) @def.function
(field name: (identifier) @name value: (function_definition)) @def.function
(function_call name: (identifier) @call)
(function_call name: (dot_index_expression table: (_) @qual field: (identifier) @mcall))
(function_call name: (method_index_expression table: (_) @qual method: (identifier) @mcall))
"#;

const ZIG: &str = r#"
(function_declaration name: (identifier) @name body: (block)) @def.function
(call_expression function: (identifier) @call)
(call_expression function: (field_expression object: (_) @qual member: (identifier) @mcall))
"#;

const R: &str = r#"
(binary_operator lhs: (identifier) @name operator: ["<-" "=" "<<-"] rhs: (function_definition)) @def.function
(binary_operator lhs: (function_definition) operator: ["->" "->>"] rhs: (identifier) @name) @def.function
(call function: (identifier) @call)
(call function: (namespace_operator lhs: (identifier) @qual rhs: (identifier) @mcall))
(call function: (extract_operator lhs: (_) @qual rhs: (identifier) @mcall))
"#;

const GDSCRIPT: &str = r#"
(function_definition name: (name) @name) @def.function
(call (identifier) @call)
(attribute (identifier) @qual . (attribute_call (identifier) @mcall))
(base_call (identifier) @mcall)
"#;

const GLEAM: &str = r#"
(function name: (identifier) @name) @def.function
(function_call function: (identifier) @call)
(function_call function: (field_access record: (_) @qual field: (label) @mcall))
(binary_expression operator: "|>" right: (identifier) @call)
(binary_expression operator: "|>" right: (field_access record: (_) @qual field: (label) @mcall))
"#;

const ELM: &str = r#"
(value_declaration (function_declaration_left (lower_case_identifier) @name)) @def.function
(function_call_expr target: (value_expr (value_qid . (lower_case_identifier) @call)))
(function_call_expr target: (value_expr (value_qid (upper_case_identifier) @qual . (dot) . (lower_case_identifier) @mcall)))
"#;

struct Grammar {
    family: &'static str,
    language: Language,
    query: Query,
}

fn grammar(path: &str) -> Option<&'static Grammar> {
    macro_rules! cached {
        ($family:literal, $crate_name:ident, $source:ident) => {{
            static CACHE: OnceLock<Grammar> = OnceLock::new();
            CACHE.get_or_init(|| {
                let language = $crate_name::LANGUAGE.into();
                let query = Query::new(&language, $source).expect(concat!("invalid ", $family, " query"));
                Grammar { family: $family, language, query }
            })
        }};
    }
    Some(match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "lua" => cached!("lua", tree_sitter_lua, LUA),
        "zig" => cached!("zig", tree_sitter_zig, ZIG),
        "r" => cached!("r", tree_sitter_r, R),
        "gd" => cached!("gdscript", tree_sitter_gdscript, GDSCRIPT),
        "gleam" => cached!("gleam", tree_sitter_gleam, GLEAM),
        "elm" => cached!("elm", tree_sitter_elm, ELM),
        _ => return None,
    })
}

pub(super) fn supports(path: &str) -> bool {
    grammar(path).is_some()
}

pub(super) fn parse(path: &str, src: &str) -> Option<(&'static str, FileFacts)> {
    thread_local! { static PARSER: RefCell<Parser> = RefCell::new(Parser::new()); }
    let grammar = grammar(path)?;
    let tree = PARSER.with_borrow_mut(|parser| {
        parser.set_language(&grammar.language).expect("compatible grammar");
        parser.parse(src, None)
    })?;
    let root = tree.root_node();
    let mut facts = FileFacts { valid_syntax: !root.has_error(), lines: src.lines().count() as u32, ..Default::default() };
    let names = grammar.query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&grammar.query, root, src.as_bytes());
    // Captures may stream before @name is available. Sort completed matches
    // by byte position to attribute even nested, same-line calls correctly.
    let mut events = Vec::new();
    while let Some(m) = matches.next() {
        let field = |key| {
            m.captures()
                .iter()
                .find(|c| names[c.index as usize] == key)
                .map(|c| &src[c.node.byte_range()])
                .filter(|s| !s.is_empty() && s.len() <= 120)
        };
        for cap in m.captures() {
            let tag = names[cap.index as usize];
            let (name, qualifier) = match tag {
                "def.function" => (field("name"), field("owner")),
                "call" | "mcall" => (field(tag), field("qual")),
                _ => continue,
            };
            if let Some(name) = name {
                events.push((cap.node, tag, name, qualifier));
            }
        }
    }
    events.sort_unstable_by_key(|(node, ..)| (node.start_byte(), std::cmp::Reverse(node.end_byte())));
    let mut stack: Vec<usize> = Vec::new();
    for (node, tag, name, qualifier) in events {
        while stack.last().is_some_and(|&j| facts.symbols[j].bytes.end <= node.start_byte()) {
            stack.pop();
        }
        let parent = stack.last().map(|&j| j as u32);
        let start = node.start_position().row as u32 + 1;
        if tag == "def.function" {
            let owner = qualifier.map(String::from);
            stack.push(facts.symbols.len());
            facts.symbols.push(SymbolFact {
                name: name.into(),
                start,
                end: node.end_position().row as u32 + 1,
                bytes: node.byte_range(),
                kind: if owner.is_some() { Kind::Method } else { Kind::Function },
                owner,
                parent,
                arity: None,
                signature: String::new(),
            });
        } else {
            // Except for Lua table methods, qualified module calls target
            // ordinary functions in the family-wide symbol namespace.
            facts.calls.push(CallFact {
                name: name.into(),
                line: start,
                from: parent,
                member: tag == "mcall" && grammar.family == "lua",
                qual: qualifier.map(String::from),
                receiver_type: None,
                arity: None,
                heritage: false,
            });
        }
    }
    Some((grammar.family, facts))
}

#[cfg(test)]
mod tests {
    use super::super::Oracle;
    use serde_json::{json, to_value};
    use std::fs;

    fn check(ext: &str, library: &str, client: &str, test: &str) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("tests")).unwrap();
        for (stem, src) in [("lib", library), ("client", client), ("tests/check", test)] {
            let path = format!("{stem}.{ext}");
            assert!(super::supports(&path));
            let (_, facts) = super::parse(&path, src).unwrap();
            assert!(facts.valid_syntax, "{path}: {src}");
            fs::write(root.join(path), src).unwrap();
        }
        let oracle = Oracle::build(root).unwrap();
        let target = format!("lib.{ext}:1#leaf");
        let answer = to_value(oracle.query(&target).unwrap()).unwrap();
        assert_eq!(answer["target"], target);
        assert_eq!(answer["callers"], json!([format!("client.{ext}:2#wrap")]));
        assert_eq!(answer["tests"], json!([format!("tests/check.{ext}")]));
        // A mention in a string or comment is not an edge, even in a test.
        let unused = to_value(oracle.query(&format!("lib.{ext}:2#unused")).unwrap()).unwrap();
        assert_eq!(unused["callers"], json!([]));
        assert_eq!(unused["tests"], json!([]));
    }

    #[test]
    fn lua() {
        check(
            "lua",
            "function lib.leaf() end\nfunction lib.unused() end\n",
            "-- lib.unused()\nfunction wrap() lib.leaf() end\n",
            "function check() wrap() end -- lib.unused()\n",
        );
    }

    #[test]
    fn zig() {
        check(
            "zig",
            "pub fn leaf() void {}\npub fn unused() void {}\n",
            "const lib = @import(\"lib.zig\");\npub fn wrap() void { lib.leaf(); }\n",
            "const client = @import(\"../client.zig\");\ntest \"unused()\" { client.wrap(); }\n",
        );
    }

    #[test]
    fn r() {
        check(
            "R",
            "leaf <- function() 1\nunused = function() 0\n",
            "# unused()\nwrap <- function() leaf()\n",
            "print('unused()')\nwrap()\n",
        );
    }

    #[test]
    fn gdscript() {
        check(
            "gd",
            "static func leaf():\tpass\nstatic func unused():\tpass\n",
            "const Lib = preload(\"res://lib.gd\")\nstatic func wrap():\n    Lib.leaf()\n",
            "const Client = preload(\"res://client.gd\")\nfunc check():\n    Client.wrap() # unused()\n",
        );
    }

    #[test]
    fn gleam() {
        check(
            "gleam",
            "pub fn leaf() { 1 }\npub fn unused() { 0 }\n",
            "import lib\npub fn wrap() { lib.leaf() }\n",
            "import client\npub fn check() { client.wrap() } // unused()\n",
        );
    }

    #[test]
    fn elm() {
        check(
            "elm",
            "leaf x = x\nunused x = x\n",
            "import Lib\nwrap x = Lib.leaf x\n",
            "import Client\ncheck x = Client.wrap x -- unused x\n",
        );
    }
}
