//! One editor, one grammar. Only the syntax tree is reusable; a local
//! change can affect bindings and call resolution throughout the file.
use super::{definitions, line_starts, FileFacts, Lang, Mode};
use std::sync::Mutex;
use tree_sitter::{InputEdit, Parser, Point, Tree};

#[derive(Default)]
pub(crate) struct BufferTree(Mutex<Option<(String, Tree)>>);

impl BufferTree {
    pub(super) fn parse(&self, parser: &mut Parser, src: &str) -> Option<Tree> {
        // Take ownership while editing. Concurrent replacements can parse
        // independently; any completed source/tree pair is a valid next base.
        let previous = self.0.lock().unwrap().take();
        let mut source = String::new();
        let tree = if let Some((old, mut tree)) = previous {
            source = old;
            if source == src {
                tree
            } else {
                tree.edit(&edit(&source, src));
                // Error recovery can depend on parse history. Use the same
                // fresh parse as a clean build for incomplete buffers.
                parser.parse(src, Some(&tree)).filter(|t| !t.root_node().has_error()).or_else(|| parser.parse(src, None))?
            }
        } else {
            parser.parse(src, None)?
        };
        if !tree.root_node().has_error() {
            src.clone_into(&mut source);
            *self.0.lock().unwrap() = Some((source, tree.clone()));
        }
        Some(tree)
    }
}

// Enclose all changes in one replacement, without splitting a UTF-8 scalar.
fn edit(old: &str, new: &str) -> InputEdit {
    let prefix = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    let start_byte = old.floor_char_boundary(prefix);
    let suffix = old[start_byte..].bytes().rev().zip(new[start_byte..].bytes().rev()).take_while(|(a, b)| a == b).count();
    let old_end_byte = old.ceil_char_boundary(old.len() - suffix);
    let new_end_byte = new.len() - (old.len() - old_end_byte);
    InputEdit {
        start_byte,
        old_end_byte,
        new_end_byte,
        start_position: point(&old[..start_byte]),
        old_end_position: point(&old[..old_end_byte]),
        new_end_position: point(&new[..new_end_byte]),
    }
}

fn point(prefix: &str) -> Point {
    let row = prefix.bytes().filter(|&b| b == b'\n').count();
    let column = prefix.len() - prefix.rfind('\n').map_or(0, |i| i + 1);
    Point::new(row, column)
}

// A held graph edit does not produce search chunks, site maps, contracts or a
// cache record. Keep the actual definition and binding passes identical.
pub(crate) fn graph_facts(lang: Option<Lang>, src: &str, buffer: Option<&BufferTree>) -> FileFacts {
    let starts = line_starts(src);
    let mut facts = FileFacts { lang, lines: starts.len() as u32, ..Default::default() };
    definitions(lang, src, &starts, &mut facts, Mode::Graph(buffer));
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacements_match_fresh_facts() {
        let check = |lang, sources: &[&str]| {
            let buffer = BufferTree::default();
            for &src in sources.iter().chain(sources.iter().rev()) {
                let facts = |cache| serde_json::to_value(graph_facts(Some(lang), src, cache)).unwrap();
                assert_eq!(facts(Some(&buffer)), facts(None), "{src}");
            }
        };
        check(
            Lang::Python,
            &[
                "def f(): return a('é')\r\ndef g(): return f()\r\n",
                "def f(): return a('ê')\r\ndef g(): return f()\r\n",
                "def f(): return a('Ī')\r\ndef g(): return f()\r\n",
                "def f():\r\n    a('Ī')\r\n    return b()\r\ndef g(): return f()\r\n",
                "def f():\r\n    a('Ī')\r\n    return b(\r\ndef g(): return f()\r\n",
                "def f():\n    return b()\ndef g(): return f()",
                "def f():\n    return b()\ndef g(): return f()\n",
            ],
        );
        check(
            Lang::Kotlin,
            &["class A { fun f() = a() }\nobject B { fun g() = b() }\n", "class A { fun f() = a()\n}\nobject B { fun g() = b() }\n"],
        );
    }
}
