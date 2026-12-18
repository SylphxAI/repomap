use super::*;
fn py_text<'a>(src: &'a str, node: tree_sitter::Node) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

/// A Python string without its quotes; any other node verbatim.
fn py_value(src: &str, node: tree_sitter::Node) -> String {
    let t = py_text(src, node).trim();
    if node.kind() == "string" {
        t.trim_matches(|c| c == '"' || c == '\'').to_string()
    } else {
        t.to_string()
    }
}

fn py_true(src: &str, node: tree_sitter::Node) -> bool {
    matches!(py_text(src, node).trim(), "True" | "true")
}

/// Last segment of a (possibly dotted) Python name: `models.CharField` -> `CharField`.
pub(super) fn py_name(text: &str) -> &str {
    text.trim().rsplit('.').next().unwrap_or(text).trim()
}

/// Positional and keyword arguments of a call.
fn py_args<'a>(src: &str, call: tree_sitter::Node<'a>) -> (Vec<tree_sitter::Node<'a>>, HashMap<String, tree_sitter::Node<'a>>) {
    let mut positional = Vec::new();
    let mut kw = HashMap::new();
    if let Some(args) = call.child_by_field_name("arguments") {
        let mut cur = args.walk();
        for a in args.named_children(&mut cur) {
            if a.kind() == "keyword_argument" {
                if let (Some(n), Some(v)) = (a.child_by_field_name("name"), a.child_by_field_name("value")) {
                    kw.insert(py_text(src, n).to_string(), v);
                }
            } else {
                positional.push(a);
            }
        }
    }
    (positional, kw)
}

/// String entries of a list/tuple.
fn py_string_list(src: &str, node: tree_sitter::Node) -> Vec<String> {
    if node.kind() == "string" {
        return vec![py_value(src, node)];
    }
    if !matches!(node.kind(), "list" | "tuple" | "set") {
        return Vec::new();
    }
    let mut cur = node.walk();
    node.named_children(&mut cur).filter(|e| e.kind() == "string").map(|e| py_value(src, e)).collect()
}

/// `unique_together` / `index_together`: one group of column names per constraint.
fn py_string_groups(src: &str, node: tree_sitter::Node) -> Vec<Vec<String>> {
    if !matches!(node.kind(), "list" | "tuple" | "set") {
        return Vec::new();
    }
    let mut cur = node.walk();
    let kids: Vec<tree_sitter::Node> = node.named_children(&mut cur).collect();
    if kids.iter().all(|k| k.kind() == "string") {
        return vec![kids.iter().map(|k| py_value(src, *k)).collect()];
    }
    kids.iter().map(|k| py_string_list(src, *k)).filter(|g| !g.is_empty()).collect()
}

/// `Meta.indexes` / `Meta.constraints`: `models.Index(...)` and `models.UniqueConstraint(...)`.
fn py_indexes(src: &str, node: tree_sitter::Node) -> Vec<IndexDef> {
    let mut out = Vec::new();
    if !matches!(node.kind(), "list" | "tuple" | "set") {
        return out;
    }
    let mut cur = node.walk();
    for e in node.named_children(&mut cur) {
        if e.kind() != "call" {
            continue;
        }
        let Some(callee) = e.child_by_field_name("function") else { continue };
        let ty = py_name(py_text(src, callee));
        // `Index`, `UniqueConstraint` and the backend index classes that end in
        // `Index` (`GinIndex`, `BTreeIndex`, `SpGistIndex`, …).
        if ty != "UniqueConstraint" && !ty.ends_with("Index") {
            continue;
        }
        let (pos, kw) = py_args(src, e);
        // `Index(fields=["a", "-b"], name=…)` or `Index("a", name=…)`.
        let columns: Vec<String> = match kw.get("fields") {
            Some(f) => py_string_list(src, *f),
            None => pos.iter().filter(|n| n.kind() == "string").map(|n| py_value(src, *n)).collect(),
        };
        let columns: Vec<String> = columns.into_iter().map(|c| c.trim_start_matches('-').to_string()).filter(|c| !c.is_empty()).collect();
        if columns.is_empty() {
            continue;
        }
        out.push(IndexDef {
            name: kw.get("name").map(|n| py_value(src, *n)).unwrap_or_default(),
            columns,
            unique: ty == "UniqueConstraint",
        });
    }
    out
}

/// One assignment in a class body, as (left, right).
fn py_assignment<'a>(stmt: tree_sitter::Node<'a>) -> Option<(tree_sitter::Node<'a>, tree_sitter::Node<'a>)> {
    let inner = if stmt.kind() == "expression_statement" { stmt.named_child(0)? } else { return None };
    if inner.kind() != "assignment" {
        return None;
    }
    Some((inner.child_by_field_name("left")?, inner.child_by_field_name("right")?))
}

/// `indexes.extend(Base.Meta.indexes)` inside a Meta body, as
/// (attribute, base class name).
fn py_meta_extends(src: &str, stmt: tree_sitter::Node) -> Option<(String, String)> {
    if stmt.kind() != "expression_statement" {
        return None;
    }
    let call = stmt.named_child(0)?;
    if call.kind() != "call" {
        return None;
    }
    let target = py_text(src, call.child_by_field_name("function")?).trim();
    let (attr, _) = target.rsplit_once(".extend")?;
    if !attr.ends_with("indexes") && !attr.ends_with("constraints") {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    let mut cur = args.walk();
    let text = py_text(src, args.named_children(&mut cur).next()?).trim();
    for suffix in [".Meta.indexes", ".Meta.constraints"] {
        if let Some(name) = text.strip_suffix(suffix) {
            return Some((attr.to_string(), name.trim().to_string()));
        }
    }
    None
}

/// A field declaration: `name = models.CharField(...)`.
fn django_field(src: &str, attr: &str, call: tree_sitter::Node) -> Option<DjangoField> {
    let ty = py_name(py_text(src, call.child_by_field_name("function")?));
    let relation = matches!(ty, "ForeignKey" | "OneToOneField" | "ManyToManyField");
    // Fields end in `Field`, relations in `Key`/`Relation`; `Manager()`, `Index()`,
    // `Q()` and the virtual `GenericForeignKey` are none of them.
    if !relation && !ty.ends_with("Field") {
        return None;
    }
    let (pos, kw) = py_args(src, call);
    let mut f = DjangoField { name: attr.to_string(), type_name: ty.to_string(), ..Default::default() };
    f.primary_key = kw.get("primary_key").map(|n| py_true(src, *n)).unwrap_or(false);
    f.nullable = kw.get("null").map(|n| py_true(src, *n)).unwrap_or(false) && !f.primary_key;
    f.unique = kw.get("unique").map(|n| py_true(src, *n)).unwrap_or(false) || ty == "OneToOneField";
    // Django indexes relation columns unless told otherwise.
    f.db_index = match kw.get("db_index") {
        Some(n) => py_true(src, *n),
        None => relation && ty != "ManyToManyField",
    };
    let column = kw.get("db_column").map(|n| py_value(src, *n)).filter(|s| !s.is_empty());
    f.column = column.unwrap_or_else(|| if relation && ty != "ManyToManyField" { format!("{attr}_id") } else { attr.to_string() });
    if ty == "ManyToManyField" {
        f.many_to_many = true;
        f.through = kw.get("through").map(|n| py_value(src, *n)).filter(|s| !s.is_empty());
        f.join_table = kw.get("db_table").map(|n| py_value(src, *n)).filter(|s| !s.is_empty());
    }
    if relation {
        f.target = kw.get("to").map(|n| py_value(src, *n)).or_else(|| pos.first().map(|n| py_value(src, *n))).filter(|s| !s.is_empty());
        f.to_field = kw.get("to_field").map(|n| py_value(src, *n)).filter(|s| !s.is_empty());
    }
    Some(f)
}

fn django_meta(src: &str, class: tree_sitter::Node, c: &mut DjangoClass) {
    c.has_meta = true;
    if let Some(sup) = class.child_by_field_name("superclasses") {
        let mut cur = sup.walk();
        for b in sup.named_children(&mut cur) {
            // `class Meta(Base.Meta)` extends the base's Meta.
            if let Some(name) = py_text(src, b).trim().strip_suffix(".Meta") {
                if !name.is_empty() {
                    c.meta_bases.push(name.to_string());
                }
            }
        }
    }
    let Some(body) = class.child_by_field_name("body") else { return };
    let mut cur = body.walk();
    for stmt in body.named_children(&mut cur) {
        let Some((left, right)) = py_assignment(stmt) else {
            if let Some((attr, name)) = py_meta_extends(src, stmt) {
                if attr.ends_with("constraints") {
                    c.meta.constraint_splats.push(name);
                } else {
                    c.meta.index_splats.push(name);
                }
            }
            continue;
        };
        if left.kind() != "identifier" {
            continue;
        }
        match py_text(src, left) {
            "abstract" => c.is_abstract = py_true(src, right),
            "proxy" => c.proxy = py_true(src, right),
            "db_table" => c.meta.db_table = Some(py_value(src, right)),
            "app_label" => c.meta.app_label = Some(py_value(src, right)),
            "indexes" | "constraints" => {
                let constraints = py_text(src, left) == "constraints";
                // `[*Base.Meta.indexes, Index(…)]` splices the base's list in.
                let mut cur = right.walk();
                for e in right.named_children(&mut cur) {
                    if e.kind() != "list_splat" {
                        continue;
                    }
                    let text = py_text(src, e).trim().trim_start_matches('*');
                    for suffix in [".Meta.indexes", ".Meta.constraints"] {
                        if let Some(name) = text.strip_suffix(suffix) {
                            let name = name.trim().to_string();
                            let is_constraint = suffix.ends_with("constraints");
                            if is_constraint {
                                c.meta.constraint_splats.push(name);
                            } else {
                                c.meta.index_splats.push(name);
                            }
                        }
                    }
                }
                let parsed = py_indexes(src, right);
                let slot = if constraints { &mut c.meta.constraints } else { &mut c.meta.indexes };
                let mut v = slot.take().unwrap_or_default();
                v.extend(parsed);
                *slot = Some(v);
            }
            "unique_together" => {
                let mut v = c.meta.unique_together.take().unwrap_or_default();
                v.extend(py_string_groups(src, right));
                c.meta.unique_together = Some(v);
            }
            "index_together" => {
                let mut v = c.meta.index_together.take().unwrap_or_default();
                v.extend(py_string_groups(src, right));
                c.meta.index_together = Some(v);
            }
            _ => {}
        }
    }
}

/// One top-level `class X(...)` in a models file.
fn django_class(src: &str, node: tree_sitter::Node) -> Option<DjangoClass> {
    let name = py_text(src, node.child_by_field_name("name")?).to_string();
    if name.is_empty() {
        return None;
    }
    let mut c = DjangoClass { name, line: line_at(src, node.start_byte()), ..Default::default() };
    if let Some(sup) = node.child_by_field_name("superclasses") {
        let mut cur = sup.walk();
        for b in sup.named_children(&mut cur) {
            let t = py_text(src, b).trim();
            if !t.is_empty() {
                c.bases.push(t.to_string());
            }
        }
    }
    let Some(body) = node.child_by_field_name("body") else { return Some(c) };
    let mut cur = body.walk();
    for stmt in body.named_children(&mut cur) {
        if stmt.kind() == "class_definition" {
            let inner = stmt.child_by_field_name("name").map(|n| py_text(src, n));
            if inner == Some("Meta") {
                django_meta(src, stmt, &mut c);
            }
            continue;
        }
        let Some((left, right)) = py_assignment(stmt) else { continue };
        if left.kind() != "identifier" || right.kind() != "call" {
            continue;
        }
        if let Some(f) = django_field(src, py_text(src, left), right) {
            c.fields.push(f);
        }
    }
    Some(c)
}

/// Every top-level class in one models file, parsed with the tree-sitter Python grammar.
pub(super) fn django_classes(src: &str) -> Vec<DjangoClass> {
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&Lang::Python.grammar()).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(src, None) else { return Vec::new() };
    let root = tree.root_node();
    let mut cur = root.walk();
    root.named_children(&mut cur).filter(|n| n.kind() == "class_definition").filter_map(|n| django_class(src, n)).collect()
}
