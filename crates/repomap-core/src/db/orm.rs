use super::sql::split_top;
use super::*;

fn to_snake(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_ascii_lowercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

fn bracket_list(s: &str) -> Vec<String> {
    s.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|x| x.split('(').next().unwrap_or(x).trim().trim_matches('"').to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

pub fn parse_prisma(schema: &mut DbSchema, path: &str, src: &str) {
    let re_block = Regex::new(r"(?m)^\s*(model|view)\s+(\w+)\s*\{").unwrap();
    let re_map = Regex::new(r#"@@map\(\s*(?:name:\s*)?"([^"]+)"\s*\)"#).unwrap();
    let re_fmap = Regex::new(r#"@map\(\s*(?:name:\s*)?"([^"]+)"\s*\)"#).unwrap();
    let re_rel = Regex::new(r"@relation\(([^)]*)\)").unwrap();
    let re_fields = Regex::new(r"fields:\s*(\[[^\]]*\])").unwrap();
    let re_refs = Regex::new(r"references:\s*(\[[^\]]*\])").unwrap();
    let re_attr_list = Regex::new(r"@@(index|unique|id)\(\s*(?:fields:\s*)?(\[[^\]]*\])").unwrap();
    let models: HashSet<String> = re_block.captures_iter(src).map(|c| c[2].to_string()).collect();
    // model name -> table name (after @@map), resolved in a first pass.
    let mut table_of: HashMap<String, String> = HashMap::new();
    let mut blocks = Vec::new();
    for c in re_block.captures_iter(src) {
        let start = c.get(0).unwrap().end();
        let end = src[start..].find("\n}").map(|e| start + e).unwrap_or(src.len());
        let body = &src[start..end];
        let table = re_map.captures(body).map(|m| m[1].to_string()).unwrap_or_else(|| c[2].to_string());
        table_of.insert(c[2].to_string(), table.clone());
        blocks.push((c[1].to_string(), c[2].to_string(), table, body.to_string(), line_at(src, c.get(0).unwrap().start())));
    }
    for (kind, model, table, body, line) in blocks {
        let mut t = Table {
            name: table,
            kind: if kind == "view" { "view".into() } else { "table".into() },
            source: format!("{path}:{line}"),
            aliases: vec![model.clone(), lower_first(&model)],
            ..Default::default()
        };
        let mut field_col: HashMap<String, String> = HashMap::new();
        for raw in body.lines() {
            let l = raw.trim();
            if l.is_empty() || l.starts_with("//") {
                continue;
            }
            if l.starts_with("@@") {
                if let Some(c) = re_attr_list.captures(l) {
                    let cols: Vec<String> = bracket_list(&c[2]).into_iter().map(|f| field_col.get(&f).cloned().unwrap_or(f)).collect();
                    match &c[1] {
                        "id" => {
                            for f in &cols {
                                if let Some(col) = t.col_mut(f) {
                                    col.primary_key = true;
                                }
                            }
                        }
                        k => t.indexes.push(IndexDef { name: String::new(), columns: cols, unique: k == "unique" }),
                    }
                }
                continue;
            }
            let mut parts = l.split_whitespace();
            let (Some(field), Some(ty)) = (parts.next(), parts.next()) else { continue };
            let base = ty.trim_end_matches('?').trim_end_matches("[]");
            if let Some(rel) = re_rel.captures(l) {
                if let (Some(f), Some(r)) = (re_fields.captures(&rel[1]), re_refs.captures(&rel[1])) {
                    let cols: Vec<String> = bracket_list(&f[1]).into_iter().map(|x| field_col.get(&x).cloned().unwrap_or(x)).collect();
                    t.foreign_keys.push(ForeignKey {
                        columns: cols,
                        ref_table: table_of.get(base).cloned().unwrap_or_else(|| base.to_string()),
                        ref_columns: bracket_list(&r[1]),
                    });
                }
                continue;
            }
            if models.contains(base) || ty.ends_with("[]") && models.contains(base) {
                continue; // relation field without a column
            }
            let colname = re_fmap.captures(l).map(|m| m[1].to_string()).unwrap_or_else(|| field.to_string());
            field_col.insert(field.to_string(), colname.clone());
            t.columns.push(Column {
                name: colname.clone(),
                data_type: base.to_ascii_lowercase(),
                nullable: ty.ends_with('?'),
                primary_key: l.contains("@id"),
            });
            if l.contains("@unique") {
                t.indexes.push(IndexDef { name: String::new(), columns: vec![colname], unique: true });
            }
        }
        schema.upsert(t);
    }
}

fn balanced(src: &str, open_at: usize) -> Option<(usize, &str)> {
    let b = src.as_bytes();
    let (open, close) = match b.get(open_at)? {
        b'{' => (b'{', b'}'),
        b'(' => (b'(', b')'),
        b'[' => (b'[', b']'),
        _ => return None,
    };
    let mut depth = 0;
    let mut quote: Option<u8> = None;
    for i in open_at..b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == q && b[i - 1] != b'\\' {
                quote = None;
            }
            continue;
        }
        match c {
            b'"' | b'\'' | b'`' => quote = Some(c),
            _ if c == open => depth += 1,
            _ if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some((i, &src[open_at + 1..i]));
                }
            }
            _ => {}
        }
    }
    None
}

pub fn parse_drizzle(schema: &mut DbSchema, path: &str, src: &str) {
    let re_table = Regex::new(
        r#"(?:export\s+)?const\s+(\w+)\s*=\s*(?:\w+\.)?(pgTable|mysqlTable|sqliteTable|table)\s*\(\s*["'`]([^"'`]+)["'`]\s*,\s*"#,
    )
    .unwrap();
    let re_type = Regex::new(r#"^\s*(\w+)\s*\(\s*(?:["'`]([^"'`]+)["'`])?"#).unwrap();
    let re_ref = Regex::new(r"\.references\(\s*\(\)\s*(?::\s*\w+\s*)?=>\s*(\w+)\.(\w+)").unwrap();
    let mut var_table: HashMap<String, String> = HashMap::new();
    for c in re_table.captures_iter(src) {
        var_table.insert(c[1].to_string(), c[3].to_string());
    }
    for c in re_table.captures_iter(src) {
        let m = c.get(0).unwrap();
        let mut at = m.end();
        // `pgTable("x", (t) => ({ ... }))` form: skip to the object literal.
        while at < src.len() && !matches!(src.as_bytes()[at], b'{') {
            if src.as_bytes()[at] == b')' {
                break;
            }
            at += 1;
        }
        let Some((_, body)) = balanced(src, at) else { continue };
        let mut t = Table {
            name: c[3].to_string(),
            kind: "table".into(),
            source: format!("{path}:{}", line_at(src, m.start())),
            aliases: vec![c[1].to_string()],
            ..Default::default()
        };
        for (_, prop) in split_top(body, ',') {
            let prop = prop.trim();
            let Some((key, val)) = prop.split_once(':') else { continue };
            let key = key.trim().trim_matches(|x| x == '"' || x == '\'');
            if key.is_empty() || key.contains(' ') {
                continue;
            }
            let Some(tc) = re_type.captures(val) else { continue };
            let colname = tc.get(2).map(|m| m.as_str().to_string()).unwrap_or_else(|| key.to_string());
            let col = Column {
                name: colname.clone(),
                data_type: tc[1].to_ascii_lowercase(),
                nullable: !val.contains(".notNull()") && !val.contains(".primaryKey()"),
                primary_key: val.contains(".primaryKey()"),
            };
            if val.contains(".unique()") {
                t.indexes.push(IndexDef { name: String::new(), columns: vec![colname.clone()], unique: true });
            }
            if let Some(r) = re_ref.captures(val) {
                let ref_table = var_table.get(&r[1]).cloned().unwrap_or_else(|| r[1].to_string());
                t.foreign_keys.push(ForeignKey { columns: vec![colname.clone()], ref_table, ref_columns: vec![to_snake(&r[2])] });
            }
            t.columns.push(col);
        }
        schema.upsert(t);
    }
}

pub fn parse_sqlalchemy(schema: &mut DbSchema, path: &str, src: &str) {
    let re_class = Regex::new(r"(?m)^([ \t]*)class\s+(\w+)\s*(?:\([^)]*\))?\s*:").unwrap();
    let re_tn = Regex::new(r#"__tablename__\s*=\s*["']([^"']+)["']"#).unwrap();
    let re_col = Regex::new(r"^(\w+)\s*(?::\s*([^=]+))?=\s*(?:\w+\.)?(Column|mapped_column)\s*\((.*)$").unwrap();
    let re_fk = Regex::new(r#"ForeignKey\(\s*["']([^"'.]+(?:\.[^"'.]+)?)\.([^"'.]+)["']"#).unwrap();
    let re_str = Regex::new(r#"^\s*["']([^"']+)["']"#).unwrap();
    let re_fk_attr = Regex::new(r"ForeignKey\(\s*([A-Za-z_]\w*)\.(\w+)\s*[,)]").unwrap();
    let re_type = Regex::new(r"(?:^|,)\s*(?:sa\.|db\.)?([A-Z]\w*)").unwrap();
    let re_mapped = Regex::new(r"Mapped\[\s*(?:Optional\[)?\s*([\w.]+)").unwrap();
    let lines: Vec<&str> = src.lines().collect();
    for c in re_class.captures_iter(src) {
        let indent = c[1].len();
        let start_line = line_at(src, c.get(0).unwrap().start()) as usize;
        let mut body: Vec<&str> = Vec::new();
        for l in lines.iter().skip(start_line) {
            if !l.trim().is_empty() && l.len() - l.trim_start().len() <= indent {
                break;
            }
            body.push(l);
        }
        let text = body.join("\n");
        // Flask-SQLAlchemy / declarative models without __tablename__ use the snake-cased class name.
        let header = c.get(0).unwrap().as_str();
        let name = match re_tn.captures(&text) {
            Some(tn) => tn[1].to_string(),
            None if (header.contains("Model") || header.contains("Base"))
                && (text.contains("Column(") || text.contains("mapped_column(")) =>
            {
                to_snake(&c[2])
            }
            None => continue,
        };
        let mut t = Table {
            name,
            kind: "table".into(),
            source: format!("{path}:{start_line}"),
            aliases: vec![c[2].to_string()],
            ..Default::default()
        };
        // Join continuation lines of multi-line Column(...) calls.
        let mut stmts: Vec<String> = Vec::new();
        let mut depth = 0i32;
        for l in &body {
            let trimmed = l.trim();
            if depth > 0 {
                if let Some(last) = stmts.last_mut() {
                    last.push(' ');
                    last.push_str(trimmed);
                }
            } else {
                stmts.push(trimmed.to_string());
            }
            depth += trimmed.matches('(').count() as i32 - trimmed.matches(')').count() as i32;
            depth = depth.max(0);
        }
        for s in stmts {
            let Some(m) = re_col.captures(&s) else { continue };
            let attr = m[1].to_string();
            let args = &m[4];
            let name = re_str.captures(args).map(|x| x[1].to_string()).unwrap_or(attr);
            let ty = m
                .get(2)
                .and_then(|a| re_mapped.captures(a.as_str()).map(|x| x[1].to_string()))
                .or_else(|| re_type.captures(args).map(|x| x[1].to_string()))
                .unwrap_or_default();
            let pk = args.contains("primary_key=True");
            let nullable = !(args.contains("nullable=False") || pk)
                && !m.get(2).is_some_and(|a| !a.as_str().contains("Optional") && !a.as_str().contains("None"));
            if let Some(fk) = re_fk.captures(args).or_else(|| re_fk_attr.captures(args)) {
                t.foreign_keys.push(ForeignKey {
                    columns: vec![name.clone()],
                    ref_table: fk[1].to_string(),
                    ref_columns: vec![fk[2].to_string()],
                });
            }
            if args.contains("unique=True") {
                t.indexes.push(IndexDef { name: String::new(), columns: vec![name.clone()], unique: true });
            }
            t.columns.push(Column { name, data_type: ty.to_ascii_lowercase(), nullable, primary_key: pk });
        }
        schema.upsert(t);
    }
}

pub fn parse_diesel(schema: &mut DbSchema, path: &str, src: &str) {
    let re_table =
        Regex::new(r"(?s)table!\s*\{\s*(?:(?:use\s[^;]*;|//[^\n]*|#\[[^\]]*\])\s*)*(?:(\w+)\.)?(\w+)\s*(?:\(([^)]*)\))?\s*\{([^}]*)\}")
            .unwrap();
    let re_col = Regex::new(r"(?m)^\s*(?:#\[[^\]]*\]\s*)*(\w+)\s*->\s*([^,\n]+),?").unwrap();
    let re_join = Regex::new(r"joinable!\s*\(\s*(\w+)\s*->\s*(\w+)\s*\(\s*(\w+)\s*\)\s*\)").unwrap();
    for c in re_table.captures_iter(src) {
        let pks: Vec<String> = c
            .get(3)
            .map(|p| p.as_str().split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
            .unwrap_or_else(|| vec!["id".into()]);
        let mut t = Table {
            schema: c.get(1).map(|s| s.as_str().to_string()).filter(|s| s != "public"),
            name: c[2].to_string(),
            kind: "table".into(),
            source: format!("{path}:{}", line_at(src, c.get(0).unwrap().start())),
            aliases: vec![c[2].to_string()],
            ..Default::default()
        };
        for col in re_col.captures_iter(&c[4]) {
            let ty = col[2].trim().to_string();
            t.columns.push(Column {
                name: col[1].to_string(),
                nullable: ty.starts_with("Nullable<"),
                data_type: ty.to_ascii_lowercase(),
                primary_key: pks.contains(&col[1].to_string()),
            });
        }
        schema.upsert(t);
    }
    for j in re_join.captures_iter(src) {
        let child = j[1].to_string();
        let fk = ForeignKey { columns: vec![j[3].to_string()], ref_table: j[2].to_string(), ref_columns: Vec::new() };
        if let Some(t) = schema.find_mut(&child) {
            t.foreign_keys.push(fk);
        }
    }
}
