use super::*;

fn strip_sql_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            out.push(c as char);
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == b'\'' || c == b'"' || c == b'`' {
            quote = Some(c);
            out.push(c as char);
            i += 1;
        } else if c == b'-' && i + 1 < b.len() && b[i + 1] == b'-' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else {
            out.push(c as char);
            i += 1;
        }
    }
    out
}

/// Split on `sep` at paren depth 0, outside quotes and `$$` bodies.
pub(super) fn split_top(s: &str, sep: char) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut dollar = false;
    let mut start = 0;
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut k = 0;
    while k < chars.len() {
        let (i, c) = chars[k];
        if dollar {
            if c == '$' && k + 1 < chars.len() && chars[k + 1].1 == '$' {
                dollar = false;
                k += 2;
                continue;
            }
            k += 1;
            continue;
        }
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            k += 1;
            continue;
        }
        match c {
            '\'' | '"' | '`' => quote = Some(c),
            '$' if k + 1 < chars.len() && chars[k + 1].1 == '$' => {
                dollar = true;
                k += 2;
                continue;
            }
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if c == sep && depth == 0 => {
                out.push((start, s[start..i].to_string()));
                start = i + c.len_utf8();
            }
            _ => {}
        }
        k += 1;
    }
    if start < s.len() {
        out.push((start, s[start..].to_string()));
    }
    out
}

/// Words, quoted identifiers and parenthesised groups as tokens.
fn sql_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == ',' {
            i += 1;
        } else if c == '(' {
            let mut depth = 0;
            let start = i;
            while i < chars.len() {
                if chars[i] == '(' {
                    depth += 1;
                } else if chars[i] == ')' {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                }
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else if c == '"' || c == '`' || c == '[' || c == '\'' {
            let close = if c == '[' { ']' } else { c };
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != close {
                i += 1;
            }
            i += 1;
            let mut tok: String = chars[start..i.min(chars.len())].iter().collect();
            // Glue a following `.name` (schema-qualified identifiers).
            while i < chars.len() && chars[i] == '.' {
                let s2 = i;
                i += 1;
                while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '(' && chars[i] != ',' {
                    i += 1;
                }
                tok.push_str(&chars[s2..i].iter().collect::<String>());
            }
            out.push(tok);
        } else {
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '(' && chars[i] != ',' {
                if chars[i] == '"' || chars[i] == '`' {
                    // "schema"."table" style continues through quotes.
                    let q = chars[i];
                    i += 1;
                    while i < chars.len() && chars[i] != q {
                        i += 1;
                    }
                }
                i += 1;
            }
            out.push(chars[start..i.min(chars.len())].iter().collect());
        }
    }
    out
}

fn paren_list(tok: &str) -> Vec<String> {
    let inner = tok.trim().trim_start_matches('(').trim_end_matches(')');
    split_top(inner, ',')
        .into_iter()
        .map(|(_, s)| {
            let s = s.trim();
            // `col ASC`, `lower(col)`, `col(10)` -> the identifier part.
            let first = s.split_whitespace().next().unwrap_or("");
            unquote(first.split('(').next().unwrap_or(first))
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn upper(t: &str) -> String {
    t.to_ascii_uppercase()
}

const COL_STOP: &[&str] = &[
    "NOT",
    "NULL",
    "PRIMARY",
    "UNIQUE",
    "REFERENCES",
    "DEFAULT",
    "CONSTRAINT",
    "CHECK",
    "GENERATED",
    "COLLATE",
    "AUTO_INCREMENT",
    "AUTOINCREMENT",
    "COMMENT",
    "ON",
    "IDENTITY",
    "AS",
];

fn parse_column(def: &str) -> Option<(Column, Option<ForeignKey>, bool)> {
    let toks = sql_tokens(def);
    let name = unquote(toks.first()?);
    if name.is_empty() {
        return None;
    }
    let mut ty = String::new();
    let mut i = 1;
    while i < toks.len() && !COL_STOP.contains(&upper(&toks[i]).as_str()) {
        if !ty.is_empty() && !toks[i].starts_with('(') {
            ty.push(' ');
        }
        ty.push_str(&toks[i]);
        i += 1;
    }
    let mut col = Column { name, data_type: ty.to_ascii_lowercase(), nullable: true, primary_key: false };
    let mut fk = None;
    let mut unique = false;
    while i < toks.len() {
        match upper(&toks[i]).as_str() {
            "NOT" if i + 1 < toks.len() && upper(&toks[i + 1]) == "NULL" => {
                col.nullable = false;
                i += 1;
            }
            "PRIMARY" => {
                col.primary_key = true;
                col.nullable = false;
            }
            "UNIQUE" => unique = true,
            "REFERENCES" if i + 1 < toks.len() => {
                let (s, t) = split_name(&toks[i + 1]);
                let ref_table = match s {
                    Some(s) => format!("{s}.{t}"),
                    None => t,
                };
                let ref_columns = if i + 2 < toks.len() && toks[i + 2].starts_with('(') { paren_list(&toks[i + 2]) } else { Vec::new() };
                fk = Some(ForeignKey { columns: vec![col.name.clone()], ref_table, ref_columns });
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    Some((col, fk, unique))
}

/// Table-level constraint or column definition inside CREATE TABLE / ALTER TABLE ADD.
fn apply_table_item(t: &mut Table, item: &str) {
    let toks = sql_tokens(item);
    if toks.is_empty() {
        return;
    }
    let mut k = 0;
    if upper(&toks[0]) == "CONSTRAINT" {
        k = 2;
    }
    if k >= toks.len() {
        return;
    }
    let head = upper(&toks[k]);
    match head.as_str() {
        "PRIMARY" => {
            if let Some(list) = toks.iter().skip(k).find(|x| x.starts_with('(')) {
                for c in paren_list(list) {
                    if let Some(col) = t.col_mut(&c) {
                        col.primary_key = true;
                        col.nullable = false;
                    }
                }
            }
        }
        "FOREIGN" => {
            let lists: Vec<&String> = toks.iter().skip(k).filter(|x| x.starts_with('(')).collect();
            if let Some(r) = toks.iter().position(|x| upper(x) == "REFERENCES") {
                if r + 1 < toks.len() && !lists.is_empty() {
                    let (s, n) = split_name(&toks[r + 1]);
                    t.foreign_keys.push(ForeignKey {
                        columns: paren_list(lists[0]),
                        ref_table: match s {
                            Some(s) => format!("{s}.{n}"),
                            None => n,
                        },
                        ref_columns: if r + 2 < toks.len() && toks[r + 2].starts_with('(') { paren_list(&toks[r + 2]) } else { Vec::new() },
                    });
                }
            }
        }
        "UNIQUE" | "KEY" | "INDEX" => {
            if let Some(list) = toks.iter().skip(k).find(|x| x.starts_with('(')) {
                let name = if k + 1 < toks.len() && !toks[k + 1].starts_with('(') && upper(&toks[k + 1]) != "KEY" {
                    unquote(&toks[k + 1])
                } else {
                    String::new()
                };
                t.indexes.push(IndexDef { name, columns: paren_list(list), unique: head == "UNIQUE" });
            }
        }
        "CHECK" | "EXCLUDE" | "FULLTEXT" | "SPATIAL" => {}
        _ => {
            if let Some((col, fk, unique)) = parse_column(item) {
                if unique {
                    t.indexes.push(IndexDef { name: String::new(), columns: vec![col.name.clone()], unique: true });
                }
                if let Some(fk) = fk {
                    t.foreign_keys.push(fk);
                }
                if let Some(existing) = t.col_mut(&col.name) {
                    *existing = col;
                } else {
                    t.columns.push(col);
                }
            }
        }
    }
}

pub fn parse_sql(schema: &mut DbSchema, path: &str, src: &str) {
    let cleaned = strip_sql_comments(src);
    let re_create = Regex::new(r"(?is)^\s*create\s+(?:or\s+replace\s+)?(?:(?:global\s+|local\s+)?(?:temp|temporary)\s+|unlogged\s+|virtual\s+)?(table|view|materialized\s+view)\s+(?:if\s+not\s+exists\s+)?([^\s(]+)").unwrap();
    let re_index = Regex::new(r"(?is)^\s*create\s+(unique\s+)?index\s+(?:concurrently\s+)?(?:if\s+not\s+exists\s+)?([^\s(]*)\s*on\s+(?:only\s+)?([^\s(]+)(?:\s+using\s+\w+)?\s*(\(.*\))").unwrap();
    let re_alter = Regex::new(r"(?is)^\s*alter\s+table\s+(?:if\s+exists\s+)?(?:only\s+)?([^\s]+)\s+(.*)$").unwrap();
    let re_drop = Regex::new(r"(?is)^\s*drop\s+(?:table|view)\s+(?:if\s+exists\s+)?([^;]+?)(?:\s+cascade|\s+restrict)?\s*$").unwrap();
    for (off, stmt) in split_top(&cleaned, ';') {
        let line = line_at(&cleaned, off + stmt.len() - stmt.trim_start().len());
        let st = stmt.trim();
        if st.is_empty() {
            continue;
        }
        if let Some(c) = re_create.captures(st) {
            let kind = if c[1].to_ascii_lowercase().contains("view") { "view" } else { "table" };
            let (s, n) = split_name(&c[2]);
            let mut t = Table { schema: s, name: n, kind: kind.into(), source: format!("{path}:{line}"), ..Default::default() };
            if kind == "table" {
                let rest = &st[c.get(0).unwrap().end()..];
                if let Some(open) = rest.find('(') {
                    // Body = the balanced group after the name.
                    let body_tok = sql_tokens(&rest[open..]).into_iter().next().unwrap_or_default();
                    let body = body_tok.trim_start_matches('(').trim_end_matches(')');
                    for (_, item) in split_top(body, ',') {
                        apply_table_item(&mut t, item.trim());
                    }
                }
            }
            if let Some(existing) = schema.find_mut(&c[2]) {
                // CREATE TABLE after a DROP in a later migration: replace.
                *existing = t;
            } else {
                schema.tables.push(t);
            }
        } else if let Some(c) = re_index.captures(st) {
            let unique = c.get(1).is_some();
            let name = unquote(&c[2]);
            let cols = paren_list(sql_tokens(&c[4]).first().map(|s| s.as_str()).unwrap_or(""));
            if let Some(t) = schema.find_mut(&c[3]) {
                t.indexes.push(IndexDef { name, columns: cols, unique });
            }
        } else if let Some(c) = re_alter.captures(st) {
            let target = c[1].to_string();
            let actions = c[2].to_string();
            for (_, act) in split_top(&actions, ',') {
                let a = act.trim();
                let toks = sql_tokens(a);
                if toks.is_empty() {
                    continue;
                }
                let verb = upper(&toks[0]);
                let Some(t) = schema.find_mut(&target) else { break };
                match verb.as_str() {
                    "ADD" => {
                        let mut rest = a[3..].trim_start();
                        let lower = rest.to_ascii_lowercase();
                        if lower.starts_with("column ") {
                            rest = rest[7..].trim_start();
                        }
                        let lower = rest.to_ascii_lowercase();
                        if lower.starts_with("if not exists ") {
                            rest = rest[14..].trim_start();
                        }
                        apply_table_item(t, rest);
                    }
                    "DROP" => {
                        let mut k = 1;
                        if k < toks.len() && upper(&toks[k]) == "COLUMN" {
                            k += 1;
                        }
                        if k + 1 < toks.len() && upper(&toks[k]) == "IF" {
                            k += 2;
                        }
                        if k < toks.len() && upper(&toks[k]) != "CONSTRAINT" {
                            let col = unquote(&toks[k]);
                            t.columns.retain(|c| !c.name.eq_ignore_ascii_case(&col));
                            t.foreign_keys.retain(|f| !f.columns.iter().any(|c| c.eq_ignore_ascii_case(&col)));
                        }
                    }
                    "RENAME" => {
                        if toks.len() >= 3 && upper(&toks[1]) == "TO" {
                            let (_, n) = split_name(&toks[2]);
                            t.name = n;
                        } else {
                            let k = if upper(toks.get(1).map(|s| s.as_str()).unwrap_or("")) == "COLUMN" { 2 } else { 1 };
                            if toks.len() > k + 2 && upper(&toks[k + 1]) == "TO" {
                                let (from, to) = (unquote(&toks[k]), unquote(&toks[k + 2]));
                                if let Some(col) = t.col_mut(&from) {
                                    col.name = to;
                                }
                            }
                        }
                    }
                    "ALTER" | "MODIFY" => {
                        let k = if toks.len() > 1 && upper(&toks[1]) == "COLUMN" { 2 } else { 1 };
                        if let Some(colname) = toks.get(k).map(|s| unquote(s)) {
                            let rest: Vec<String> = toks.iter().skip(k + 1).map(|s| upper(s)).collect();
                            if let Some(col) = t.col_mut(&colname) {
                                if rest.windows(2).any(|w| w[0] == "SET" && w[1] == "NOT") {
                                    col.nullable = false;
                                } else if rest.windows(2).any(|w| w[0] == "DROP" && w[1] == "NOT") {
                                    col.nullable = true;
                                } else if let Some(p) = rest.iter().position(|x| x == "TYPE") {
                                    if let Some(ty) = toks.get(k + 1 + p + 1) {
                                        col.data_type = ty.to_ascii_lowercase();
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some(c) = re_drop.captures(st) {
            for (_, name) in split_top(&c[1], ',') {
                let (s, n) = split_name(name.trim());
                schema.tables.retain(|t| !(t.name.eq_ignore_ascii_case(&n) && (s.is_none() || t.schema == s)));
            }
        }
    }
}
