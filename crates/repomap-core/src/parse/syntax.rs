use super::*;
struct RawDef {
    arity: Option<usize>,
    kind: Kind,
    name: String,
    start_byte: usize,
    end_byte: usize,
    owner: Option<String>,
}

/// Follow only the declarator/name spine, never parameter types or the body.
/// C++ scopes nest to the right; the last scope is the graph's immediate owner.
fn cpp_callable(mut node: tree_sitter::Node) -> Option<(Option<tree_sitter::Node>, tree_sitter::Node)> {
    let mut owner = None;
    loop {
        node = match node.kind() {
            "function_definition" | "function_declarator" | "pointer_declarator" => node.child_by_field_name("declarator")?,
            "reference_declarator" | "parenthesized_declarator" => {
                let mut cursor = node.walk();
                let inner = node.named_children(&mut cursor).find(|n| !n.is_extra())?;
                inner
            }
            "qualified_identifier" => {
                owner = node.child_by_field_name("scope").map(|scope| scope.child_by_field_name("name").unwrap_or(scope));
                node.child_by_field_name("name")?
            }
            "template_function" | "template_method" => node.child_by_field_name("name")?,
            "identifier" | "field_identifier" | "destructor_name" | "operator_name" => {
                return Some((owner, node));
            }
            _ => return None,
        };
    }
}

pub(crate) fn oracle_facts(lang: Lang, src: &str, pairs: &mut Vec<(String, String)>) -> FileFacts {
    let mut facts = FileFacts { lang: Some(lang), ..Default::default() };
    let fixed = (lang == Lang::Kotlin).then(|| kotlin_semicolons(src));
    let src = fixed.as_deref().unwrap_or(src);
    parse_code(lang, src, &line_starts(src), &mut facts, Mode::Oracle(pairs));
    facts
}

pub(super) fn parse_code(lang: Lang, src: &str, line_starts: &[usize], facts: &mut FileFacts, mode: Mode<'_>) {
    let tree = PARSERS.with(|cell| {
        let mut map = cell.borrow_mut();
        let parser = map.entry(lang).or_insert_with(|| {
            let mut p = Parser::new();
            p.set_language(&lang.grammar()).expect("grammar version");
            p
        });
        match mode {
            Mode::Graph(Some(buffer)) => buffer.parse(parser, src),
            _ => parser.parse(src, None),
        }
    });
    let Some(tree) = tree else { return };
    if matches!(mode, Mode::Full) {
        facts.sites = super::sites::collect(tree.root_node(), line_starts.len());
        if lang == Lang::Rust && src.contains("include") {
            facts.inclusions = super::inclusion::collect(tree.root_node(), src);
        }
    }
    let mut pairs = match mode {
        Mode::Oracle(pairs) => Some(pairs),
        _ => None,
    };
    facts.valid_syntax = !tree.root_node().has_error();
    if lang == Lang::Go {
        facts.go = if pairs.is_some() { super::go::oracle(tree.root_node(), src) } else { super::go::collect(tree.root_node(), src) };
    }
    let query = lang.query();
    let names = query.capture_names();
    let bytes = src.as_bytes();
    let text = |n: tree_sitter::Node| n.utf8_text(bytes).unwrap_or("").to_string();

    let mut defs: Vec<RawDef> = Vec::new();
    let mut impls: Vec<(usize, usize, String)> = Vec::new();
    // Keep the complete receiver next to the existing short qualifier for
    // module lookups, plus the matched AST node to avoid re-descending from root.
    type RawCall<'src, 't> = (String, usize, bool, Option<String>, bool, Option<&'src str>, Option<tree_sitter::Node<'t>>);
    let mut calls: Vec<RawCall> = Vec::new();
    let mut imports: Vec<String> = Vec::new();
    let mut bindings = bindings::Bindings::default();
    if lang == Lang::Rust {
        bindings.rust_modules(tree.root_node(), src);
    }

    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), bytes);
    while let Some(m) = matches.next() {
        let mut def: Option<(Kind, tree_sitter::Node)> = None;
        let mut name: Option<String> = None;
        let mut owner: Option<String> = None;
        let mut scope_impl: Option<tree_sitter::Node> = None;
        let mut scope_type: Option<String> = None;
        let mut import_from: Option<String> = None;
        let mut import_name: Option<String> = None;
        let mut qual: Option<String> = None;
        let mut receiver = None;
        let mut mcall: Option<(String, usize, tree_sitter::Node)> = None;
        for cap in m.captures() {
            let cname = names[cap.index as usize];
            match cname {
                "cpp.definition" => {
                    if let Some((scope, id)) = cpp_callable(cap.node) {
                        def = Some((Kind::Function, cap.node));
                        name = Some(text(id));
                        owner = scope.map(text);
                    }
                }
                "cpp.call" => {
                    if let Some((scope, id)) = cpp_callable(cap.node) {
                        calls.push((text(id), id.start_byte(), false, scope.map(text), scope.is_some(), None, Some(id)));
                    }
                }
                "name" => name = Some(text(cap.node)),
                "owner" => owner = Some(text(cap.node)),
                "call" => calls.push((text(cap.node), cap.node.start_byte(), false, None, false, None, Some(cap.node))),
                "mcall" => mcall = Some((text(cap.node), cap.node.start_byte(), cap.node)),
                "qual" => {
                    let raw = cap.node.utf8_text(bytes).unwrap_or("");
                    qual = Some(qualifier(raw));
                    receiver = Some(raw);
                }
                "ref" => calls.push((text(cap.node), cap.node.start_byte(), true, None, false, None, None)),
                "import" => {
                    imports.push(clean_import(&text(cap.node)));
                    bindings.import(lang, cap.node, src);
                }
                "import.mod" => imports.push(format!("mod:{}", text(cap.node))),
                "import.from" => import_from = Some(text(cap.node)),
                "import.name" => import_name = Some(text(cap.node)),
                "scope.impl" => scope_impl = Some(cap.node),
                "scope.type" => scope_type = Some(text(cap.node)),
                other => {
                    if let Some(kind) = other.strip_prefix("def.").and_then(Kind::from_capture) {
                        def = Some((kind, cap.node));
                    }
                }
            }
        }
        if let Some((name, byte, node)) = mcall {
            calls.push((name, byte, false, qual.take(), true, receiver, Some(node)));
        }
        if let (Some(from), Some(n)) = (import_from, import_name) {
            let joined = if from.ends_with('.') { format!("{from}{n}") } else { format!("{from}.{n}") };
            imports.push(joined);
        }
        if let (Some(node), Some(ty)) = (scope_impl, scope_type) {
            if let (Some(pairs), Some(tr)) = (pairs.as_deref_mut(), node.child_by_field_name("trait")) {
                let base = tr.child_by_field_name("type").unwrap_or(tr);
                let name = base.child_by_field_name("name").unwrap_or(base);
                pairs.push((text(name), ty.clone()));
            }
            impls.push((node.start_byte(), node.end_byte(), ty));
        }
        if let (Some((kind, node)), Some(name)) = (def, name) {
            // TS overload signatures are declarations, not competing implementations.
            if pairs.is_some() && node.kind() == "function_signature" && matches!(lang, Lang::TypeScript | Lang::Tsx) {
                continue;
            }
            if name.is_empty() || name.len() > 120 {
                continue;
            }
            if kind.is_callable() {
                bindings.function(lang, node, src);
            }
            defs.push(RawDef {
                arity: node.child_by_field_name("parameters").and_then(|args| arity::fixed_arity(args, src, true)),
                kind,
                name,
                start_byte: node.start_byte(),
                end_byte: node.end_byte(),
                owner: owner.map(|o| o.rsplit("::").next().unwrap_or(&o).to_string()),
            });
        }
    }

    // Deduplicate: the same node may match several patterns (Go type specs).
    defs.sort_by(|a, b| a.start_byte.cmp(&b.start_byte).then(b.end_byte.cmp(&a.end_byte)));
    defs.dedup_by(|b, a| a.start_byte == b.start_byte && a.name == b.name);

    // Nesting via a stack of open definitions.
    let mut stack: Vec<usize> = Vec::new();
    let mut symbols: Vec<SymbolFact> = Vec::with_capacity(defs.len());
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(defs.len());
    for d in defs {
        while let Some(&top) = stack.last() {
            if spans[top].1 <= d.start_byte {
                stack.pop();
            } else {
                break;
            }
        }
        let parent = stack.last().copied();
        let mut kind = d.kind;
        let mut owner = d.owner;
        if owner.is_none() {
            if let Some(p) = parent {
                if symbols[p].kind.is_container() {
                    owner = Some(symbols[p].name.clone());
                }
            }
        }
        if owner.is_none() {
            if let Some((_, _, ty)) = impls.iter().filter(|(s, e, _)| *s <= d.start_byte && d.end_byte <= *e).min_by_key(|(s, e, _)| e - s)
            {
                owner = Some(ty.clone());
            }
        }
        if kind == Kind::Function && owner.is_some() && parent.is_none_or(|p| symbols[p].kind.is_container()) {
            kind = Kind::Method;
        }
        let start = line_of(line_starts, d.start_byte);
        let end = line_of(line_starts, d.end_byte.saturating_sub(1).max(d.start_byte));
        let sig_line = &src[line_starts[(start - 1) as usize]..];
        let sig_line = sig_line.split_once('\n').map_or(sig_line, |(l, _)| l).trim_end_matches('\r').trim();
        let signature = if pairs.is_some() {
            String::new()
        } else if sig_line.len() <= 160 {
            sig_line.to_owned()
        } else {
            sig_line.chars().take(160).collect()
        };
        symbols.push(SymbolFact {
            arity: d.arity,
            bytes: d.start_byte..d.end_byte,
            name: d.name,
            kind,
            start,
            end,
            owner,
            parent: parent.map(|p| p as u32),
            signature,
        });
        spans.push((d.start_byte, d.end_byte));
        stack.push(symbols.len() - 1);
    }

    imports.retain(|s| !s.is_empty());
    imports.sort();
    imports.dedup();
    if matches!(lang, Lang::TypeScript | Lang::Tsx | Lang::JavaScript) {
        facts.reexports = reexports::collect(tree.root_node(), src, &imports, &bindings);
    }
    if lang == Lang::Python {
        facts.reexports = bindings.forwards(&imports);
    } else if lang == Lang::Rust {
        let mut names = std::collections::HashSet::new();
        let mut it = tree.root_node().walk();
        for node in tree.root_node().named_children(&mut it).filter(|n| n.kind() == "use_declaration") {
            if node.named_child(0).is_some_and(|n| n.kind() == "visibility_modifier") {
                if let Some(arg) = node.child_by_field_name("argument") {
                    names.insert(text(arg));
                }
            }
        }
        facts.reexports =
            bindings.forwards(&imports).into_iter().filter(|e| e.import.is_some_and(|i| names.contains(&imports[i as usize]))).collect();
    }
    // Attribute each call to its innermost enclosing callable/container definition.
    let mut call_facts = Vec::with_capacity(calls.len());
    for (name, byte, heritage, qual, member, receiver, call_node) in calls {
        if name.is_empty() || name.len() > 120 {
            continue;
        }
        let from = innermost(&spans, byte);
        if !heritage && (!member || receiver.is_some()) && (lang != Lang::Rust || !member) {
            if let Some(binding) = bindings.binding(call_facts.len() as u32, &name, byte, receiver, &imports) {
                facts.bindings.push(binding);
            }
        }
        let arity = if heritage { None } else { call_node.and_then(|node| arity::call(node, byte, src)) };
        let receiver_type = receiver.and_then(|r| call_node.and_then(|node| super::receiver::annotation(lang, node, byte, r, src)));
        call_facts.push(CallFact {
            receiver_type,
            arity,
            name,
            line: line_of(line_starts, byte),
            from: from.map(|i| i as u32),
            heritage,
            qual,
            member,
        });
    }
    facts.symbols = symbols;
    facts.calls = call_facts;
    facts.imports = imports;
    if pairs.is_some() && lang == Lang::Go {
        super::go_receiver::refine(tree.root_node(), src, facts);
    }
}

fn innermost(spans: &[(usize, usize)], byte: usize) -> Option<usize> {
    // spans are sorted by start; the innermost containing span is the last one
    // starting before `byte` that also ends after it.
    let idx = spans.partition_point(|(s, _)| *s <= byte);
    let mut best: Option<usize> = None;
    for i in (0..idx).rev() {
        let (s, e) = spans[i];
        if s <= byte && byte < e {
            match best {
                Some(b) if spans[b].1 - spans[b].0 <= e - s => {}
                _ => best = Some(i),
            }
            // A containing span found; ancestors are wider, so stop once we
            // reach a span that cannot be tighter.
            if best == Some(i) {
                break;
            }
        }
    }
    best
}

/// Last path segment of a receiver expression: `a.b.c` -> `c`, `crate::x::Foo` -> `Foo`,
/// `this` -> `this`. Complex receivers (calls, literals) yield an empty string.
fn qualifier(raw: &str) -> String {
    let t = raw.trim();
    if t.len() > 80 || t.contains(['(', '[', '"', '\'', ' ', '\n']) {
        return String::new();
    }
    let t = t.trim_start_matches('&').trim_start_matches('*').trim_start_matches('$').trim_start_matches('@');
    let last = t.rsplit(['.', ':', '>', '\\']).find(|s| !s.is_empty()).unwrap_or(t);
    last.split('<').next().unwrap_or(last).to_string()
}

fn clean_import(raw: &str) -> String {
    let t = raw.trim();
    let t = t.trim_matches(|c| c == '"' || c == '\'' || c == '`' || c == '<' || c == '>');
    t.to_string()
}
