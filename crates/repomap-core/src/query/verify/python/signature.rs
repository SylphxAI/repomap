//! Python call shapes only. Annotations, default values and the names of variadic
//! parameters don't affect binding. No implicit receiver is assumed.
use std::collections::{BTreeMap, BTreeSet, HashSet};
use tree_sitter::Node;

#[derive(Debug, PartialEq, Eq)]
struct Parameter {
    index: usize,
    required: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Signature {
    // In declaration order: positional-only, positional-or-keyword, keyword-only.
    params: BTreeMap<String, Parameter>,
    positional_only: usize,
    positional: usize,
    varargs: bool,
    kwargs: bool,
}

#[derive(Debug, Default)]
pub(super) struct Arguments {
    positional: usize,
    keywords: BTreeSet<String>,
}

fn first_child(node: Node) -> Option<Node> {
    node.named_children(&mut node.walk()).find(|n| !n.is_extra())
}

fn identifier<'a>(node: Node, src: &'a str) -> Option<&'a str> {
    let name = src.get(node.byte_range())?;
    (node.kind() == "identifier" && !matches!(name, "async" | "await" | "__debug__")).then_some(name)
}

impl Signature {
    pub(super) fn parse(parameters: Node, src: &str) -> Option<Self> {
        if parameters.kind() != "parameters" || parameters.has_error() {
            return None;
        }
        let mut sig = Self::default();
        let mut seen = HashSet::new();
        let mut keyword_only = false;
        let mut default_seen = false;
        for p in parameters.named_children(&mut parameters.walk()).filter(|p| !p.is_extra()) {
            if sig.kwargs {
                return None; // **kwargs must be last
            }
            // A typed parameter can wrap an identifier, *args or **kwargs.
            let p = if p.kind() == "typed_parameter" { first_child(p)? } else { p };
            let id = match p.kind() {
                "positional_separator" if !keyword_only && sig.positional > 0 && sig.positional_only == 0 => {
                    sig.positional_only = sig.positional;
                    continue;
                }
                "keyword_separator" if !keyword_only => {
                    keyword_only = true;
                    continue;
                }
                "identifier" => p,
                "default_parameter" | "typed_default_parameter" => p.child_by_field_name("name")?,
                "list_splat_pattern" if !keyword_only => first_child(p)?,
                "dictionary_splat_pattern" => first_child(p)?,
                _ => return None,
            };
            let name = identifier(id, src)?;
            if !seen.insert(name) {
                return None;
            }
            match p.kind() {
                "list_splat_pattern" => {
                    sig.varargs = true;
                    keyword_only = true;
                }
                "dictionary_splat_pattern" => sig.kwargs = true,
                _ => {
                    let required = p.kind() == "identifier";
                    if !keyword_only {
                        if required && default_seen {
                            return None;
                        }
                        default_seen = !required;
                        sig.positional += 1;
                    }
                    sig.params.insert(name.to_owned(), Parameter { index: sig.params.len(), required });
                }
            }
        }
        // A bare * must introduce at least one named keyword-only parameter.
        if keyword_only && !sig.varargs && sig.params.len() == sig.positional {
            return None;
        }
        Some(sig)
    }

    pub(super) fn conflict(&self, args: &Arguments) -> Option<(&'static str, String)> {
        let expected = self.positional;
        let found = args.positional;
        if found != expected
            && args.keywords.is_empty()
            && !self.varargs
            && !self.kwargs
            && self.positional_only == 0
            && expected == self.params.len()
            && self.params.values().all(|p| p.required)
        {
            return Some(("arity", format!("expects {expected} positional arguments, found {found}")));
        }
        if found > expected && !self.varargs {
            return Some(("binding", format!("expects at most {expected} positional arguments, found {found}")));
        }
        let filled = found.min(expected);
        for name in &args.keywords {
            match self.params.get(name) {
                None if !self.kwargs => return Some(("binding", format!("got an unexpected keyword argument '{name}'"))),
                Some(p) if p.index < self.positional_only => {
                    // A keyword matching a positional-only name can go into **kwargs instead.
                    if !self.kwargs {
                        return Some(("binding", format!("got positional-only argument '{name}' as a keyword")));
                    }
                }
                Some(p) if p.index < filled => return Some(("binding", format!("got multiple values for argument '{name}'"))),
                _ => {}
            }
        }
        let (name, p) = self
            .params
            .iter()
            .filter(|(name, p)| p.required && p.index >= filled && (p.index < self.positional_only || !args.keywords.contains(*name)))
            .min_by_key(|(_, p)| p.index)?;
        let kind = if p.index < expected { "positional" } else { "keyword-only" };
        Some(("binding", format!("is missing required {kind} argument '{name}'")))
    }
}

impl Arguments {
    pub(super) fn parse(arguments: Node, src: &str) -> Option<Self> {
        if arguments.has_error() {
            return None;
        }
        let mut args = Self::default();
        match arguments.kind() {
            "generator_expression" => args.positional = 1,
            "argument_list" => {
                for arg in arguments.children(&mut arguments.walk()).filter(|n| !n.is_extra()) {
                    match arg.grammar_name() {
                        "(" | ")" => continue,
                        "," if args.positional > 0 || !args.keywords.is_empty() => continue,
                        "," | "list_splat" | "dictionary_splat" | "parenthesized_list_splat" | "as_pattern" => return None,
                        "keyword_argument" => {
                            let name = identifier(arg.child_by_field_name("name")?, src)?;
                            if !args.keywords.insert(name.to_owned()) {
                                return None;
                            }
                        }
                        _ if args.keywords.is_empty() => args.positional += 1,
                        _ => return None, // positional after keyword
                    }
                }
            }
            _ => return None,
        }
        Some(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(params: &str, args: &str) -> (Option<Signature>, Option<Arguments>) {
        let src = format!("def f({params}): pass\nf({args})\n");
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&tree_sitter_python::LANGUAGE.into()).unwrap();
        let tree = parser.parse(&src, None).unwrap();
        let root = tree.root_node();
        let params = root.named_child(0).unwrap().child_by_field_name("parameters").unwrap();
        let args = root.named_child(1).unwrap().named_child(0).unwrap().child_by_field_name("arguments").unwrap();
        (Signature::parse(params, &src), Arguments::parse(args, &src))
    }

    fn conflict(params: &str, args: &str) -> Option<(&'static str, String)> {
        let (sig, args) = parse(params, args);
        sig.unwrap().conflict(&args.unwrap())
    }

    #[test]
    fn explicit_arguments() {
        assert_eq!(conflict("a, b: int, c", "1, 2"), Some(("arity", "expects 3 positional arguments, found 2".into())));
        assert_eq!(conflict("a", "x for x in xs"), None);
        assert_eq!(conflict("a, # comment\nb: int = 0, *, c, d=1", "c=0, # comment\na=g(*xs)"), None);
        for args in ["1", "1, 2, 3, c=0", "1, a=2, c=0", "1, c=0, z=2"] {
            assert_eq!(conflict("a, b=1, *, c", args).unwrap().0, "binding");
        }
    }

    #[test]
    fn positional_only_names_can_also_be_extra_keywords() {
        let params = "a: str, /, b=0, *xs: int, c: int, **kw: str";
        assert_eq!(conflict(params, "1, 2, 3, a=4, c=5, other=6"), None);
        assert!(conflict(params, "a=4, c=5").is_some());
        assert!(conflict(params, "1, 2, 3").is_some());
        assert!(conflict("a, /", "a=4").is_some());
    }

    #[test]
    fn skip_ambiguous_or_invalid_shapes() {
        for params in ["a, a", "a=1, /, b", "*, **kw", "*xs, *ys", "**kw, a", "a, /, /"] {
            assert!(parse(params, "").0.is_none(), "{params}");
        }
        for args in ["*xs", "**kw", "(*xs)", "a=1, 2", "a=1, a=2", "a=", ","] {
            assert!(parse("", args).1.is_none(), "{args}");
        }
    }
}
