//! Read significant tokens from the existing Rust tree, including nested token
//! trees (e.g. assert_eq!). Strings and comments are opaque, not Rust code.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use tree_sitter::Node;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Literal {
    pub path: String,
    pub line: usize,
    pub kind: String,
}

pub(crate) fn collect(root: Node, src: &str) -> Vec<Literal> {
    let mut cursor = root.walk();
    let mut found = Vec::new();
    let (mut state, mut kind, mut line, mut close, mut path) = (0, "", 0, "", None);
    loop {
        let n = cursor.node();
        let token = match n.kind() {
            "line_comment" | "block_comment" => None,
            "string_literal" | "raw_string_literal" => Some(4),
            "char_literal" => Some(0),
            _ if cursor.goto_first_child() => continue,
            _ => {
                let text = &src[n.byte_range()];
                let name = text.strip_prefix("r#").unwrap_or(text);
                Some(match name {
                    "include" | "include_str" | "include_bytes" => {
                        kind = name;
                        line = n.start_position().row + 1;
                        1
                    }
                    "!" => 2,
                    "(" | "[" | "{" => {
                        close = match text {
                            "(" => ")",
                            "[" => "]",
                            _ => "}",
                        };
                        3
                    }
                    "," => 5,
                    ")" | "]" | "}" if text == close => 6,
                    _ => 0,
                })
            }
        };
        if let Some(token) = token {
            state = crate::kernels::include_token(state, token);
            if state == 4 {
                path = syn::parse_str::<syn::LitStr>(&src[n.byte_range()]).ok().filter(|s| s.suffix().is_empty()).map(|s| s.value());
            } else if state == 6 {
                if let Some(path) = path.take() {
                    found.push(Literal { path, line, kind: kind.into() });
                }
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return found;
            }
        }
    }
}
