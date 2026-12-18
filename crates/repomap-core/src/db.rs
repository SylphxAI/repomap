//! Database map: tables, columns, foreign keys and indexes, from a live
//! database (introspected by the binary) or from schema sources in the repo:
//! SQL migrations, Prisma, Drizzle, SQLAlchemy, Diesel and Django models.
//! Tables are linked to the code that queries them.

mod sql;
pub use sql::*;
mod orm;
pub use orm::*;
mod django;
pub use django::*;
mod render;
#[cfg(test)]
mod tests;

use crate::index::Index;
use crate::lang::Lang;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Column {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ForeignKey {
    pub columns: Vec<String>,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct IndexDef {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CodeRef {
    pub file: String,
    pub line: u32,
    pub symbol: Option<String>,
    pub via: &'static str,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Table {
    /// Non-default schema (`public`/`main`/database default are omitted).
    pub schema: Option<String>,
    pub name: String,
    pub kind: String,
    pub columns: Vec<Column>,
    pub foreign_keys: Vec<ForeignKey>,
    pub indexes: Vec<IndexDef>,
    /// Where the definition came from: `file:line`, or the live database kind.
    pub source: String,
    /// ORM identifiers that stand for this table in code (model, variable, module).
    pub aliases: Vec<String>,
    pub used_by: Vec<CodeRef>,
}

impl Table {
    pub fn key(&self) -> String {
        match &self.schema {
            Some(s) => format!("{s}.{}", self.name),
            None => self.name.clone(),
        }
    }
    fn col_mut(&mut self, name: &str) -> Option<&mut Column> {
        self.columns.iter_mut().find(|c| c.name.eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct DbSchema {
    /// `postgres`, `mysql`, `sqlite`, or `repo` for static sources.
    pub origin: String,
    pub sources: Vec<String>,
    pub tables: Vec<Table>,
}

impl DbSchema {
    pub fn table(&self, name: &str) -> Option<&Table> {
        let n = name.trim().trim_matches('"');
        self.tables
            .iter()
            .find(|t| t.key().eq_ignore_ascii_case(n))
            .or_else(|| self.tables.iter().find(|t| t.name.eq_ignore_ascii_case(n)))
            .or_else(|| self.tables.iter().find(|t| t.aliases.iter().any(|a| a.eq_ignore_ascii_case(n))))
    }

    fn upsert(&mut self, t: Table) -> usize {
        if let Some(i) = self.tables.iter().position(|x| x.key().eq_ignore_ascii_case(&t.key())) {
            let old = &mut self.tables[i];
            // Prefer the ORM definition as the source: code links resolve through it.
            if !t.source.to_ascii_lowercase().contains(".sql:") && old.source.to_ascii_lowercase().contains(".sql:") {
                old.source = t.source.clone();
            }
            for c in t.columns {
                if old.col_mut(&c.name).is_none() {
                    old.columns.push(c);
                }
            }
            old.foreign_keys.extend(t.foreign_keys);
            old.indexes.extend(t.indexes);
            for a in t.aliases {
                if !old.aliases.contains(&a) {
                    old.aliases.push(a);
                }
            }
            i
        } else {
            self.tables.push(t);
            self.tables.len() - 1
        }
    }

    fn find_mut(&mut self, name: &str) -> Option<&mut Table> {
        let (schema, n) = split_name(name);
        self.tables.iter_mut().find(|t| {
            t.name.eq_ignore_ascii_case(&n)
                && (schema.is_none() || t.schema.as_deref().map(|s| s.eq_ignore_ascii_case(schema.as_deref().unwrap())).unwrap_or(false))
        })
    }
}

// ---------------------------------------------------------------- identifiers

fn unquote(s: &str) -> String {
    s.trim().trim_matches(|c| c == '"' || c == '`' || c == '[' || c == ']' || c == '\'').to_string()
}

/// `"public"."users"` -> (None, users); `auth.users` -> (Some(auth), users).
pub fn split_name(raw: &str) -> (Option<String>, String) {
    let parts: Vec<String> = raw.split('.').map(unquote).filter(|p| !p.is_empty()).collect();
    match parts.len() {
        0 => (None, String::new()),
        1 => (None, parts[0].clone()),
        _ => {
            let schema = parts[parts.len() - 2].clone();
            let name = parts[parts.len() - 1].clone();
            if matches!(schema.to_ascii_lowercase().as_str(), "public" | "main" | "dbo") {
                (None, name)
            } else {
                (Some(schema), name)
            }
        }
    }
}

// ---------------------------------------------------------------- from repo

/// Static schema from the repository's schema sources.
pub fn from_repo(index: &Index) -> DbSchema {
    let mut schema = DbSchema { origin: "repo".into(), ..Default::default() };
    let mut sql_files: Vec<&str> = Vec::new();
    for f in &index.files {
        let p = f.path.as_str();
        let lower = p.to_ascii_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        // Down / rollback migrations undo schema; seeds and fixtures hold data.
        let rollback = name == "down.sql" || name.ends_with(".down.sql") || name.contains("rollback") || name.starts_with("down");
        if lower.ends_with(".sql") && !f.is_test && !rollback && !lower.contains("seed") && !lower.contains("fixture") {
            sql_files.push(p);
        }
    }
    // Migrations apply in path order (timestamps/sequence numbers sort).
    sql_files.sort();
    let read = |p: &str| std::fs::read_to_string(index.root.join(p)).ok();
    let mut sources: Vec<String> = Vec::new();
    for p in &sql_files {
        if let Some(src) = read(p) {
            let before = schema.tables.len();
            parse_sql(&mut schema, p, &src);
            if schema.tables.len() != before || src.to_ascii_lowercase().contains("alter table") {
                sources.push(p.to_string());
            }
        }
    }
    // ORM sources override/extend SQL (they carry model names for linking).
    let re_auth = Regex::new(r#"AUTH_USER_MODEL\s*[:=]\s*["']([\w.]+)["']"#).unwrap();
    let mut auth_user_model: Option<String> = None;
    // Django models are parsed after this loop: a base, a `ForeignKey` or a
    // `"app.Model"` string can name a model in another app.
    let mut django_files: Vec<django::DjangoFile> = Vec::new();
    for f in &index.files {
        let p = f.path.as_str();
        let lower = p.to_ascii_lowercase();
        if f.is_test {
            continue;
        }
        let parsed = if lower.ends_with(".prisma") {
            read(p).map(|s| parse_prisma(&mut schema, p, &s)).is_some()
        } else if lower.ends_with(".ts") || lower.ends_with(".js") || lower.ends_with(".mts") {
            match read(p) {
                Some(s)
                    if s.contains("drizzle-orm") && (s.contains("pgTable(") || s.contains("mysqlTable(") || s.contains("sqliteTable(")) =>
                {
                    parse_drizzle(&mut schema, p, &s);
                    true
                }
                _ => false,
            }
        } else if lower.ends_with(".py") {
            match read(p) {
                // Alembic revisions describe changes, not models.
                Some(s)
                    if !lower.contains("/versions/")
                        && !s.contains("from alembic import op")
                        && (s.contains("__tablename__")
                            || (s.contains("sqlalchemy") || s.contains("db.Model"))
                                && (s.contains("Column(") || s.contains("mapped_column("))) =>
                {
                    parse_sqlalchemy(&mut schema, p, &s);
                    true
                }
                // Django models: `models.py` and `models/` packages.
                Some(s)
                    if django::is_django_models_file(&lower)
                        && (s.contains("models.Model") || s.contains("django.db") || s.contains("django.contrib")) =>
                {
                    django_files.push(django::models_file(p, &s));
                    true
                }
                Some(s) => {
                    // `AUTH_USER_MODEL = "accounts.User"` names the model `settings.AUTH_USER_MODEL` stands for.
                    if lower.contains("settings") {
                        if let Some(c) = re_auth.captures(&s) {
                            auth_user_model = Some(c[1].to_string());
                        }
                    }
                    false
                }
                None => false,
            }
        } else if lower.ends_with(".rs") {
            match read(p) {
                Some(s) if s.contains("table!") && s.contains("->") => {
                    parse_diesel(&mut schema, p, &s);
                    true
                }
                _ => false,
            }
        } else {
            false
        };
        if parsed {
            sources.push(p.to_string());
        }
    }
    django::django_schema(&mut schema, django_files, auth_user_model.as_deref());
    sources.dedup();
    schema.sources = sources;
    schema.tables.sort_by_key(|a| a.key());
    schema
}

// ---------------------------------------------------------------- code links

/// Link each table to the code that queries it: raw SQL (`FROM users`), Prisma
/// (`prisma.user.findMany`), Diesel (`users::table`) and ORM models or
/// variables (Django `Post.objects`) used by files that import their
/// definition.
pub fn link_code(index: &Index, schema: &mut DbSchema) {
    if schema.tables.is_empty() {
        return;
    }
    let esc = |s: &str| regex::escape(s);
    let names: Vec<String> = schema.tables.iter().map(|t| t.name.clone()).collect();
    let alt = names.iter().map(|n| esc(n)).collect::<Vec<_>>().join("|");
    let Ok(re_sql) = Regex::new(&format!(r#"(?i)\b(?:from|join|into|update|table|exists)\s+["`\[]?(?:\w+["`\]]?\.["`\[]?)?({alt})\b"#))
    else {
        return;
    };
    let prisma: Vec<(usize, String)> = schema
        .tables
        .iter()
        .enumerate()
        .flat_map(|(i, t)| {
            t.aliases.iter().filter(|a| a.chars().next().is_some_and(|c| c.is_ascii_lowercase())).map(move |a| (i, a.clone()))
        })
        .collect();
    let re_prisma = if prisma.is_empty() {
        None
    } else {
        Regex::new(&format!(
            r"\b(?:prisma|db|tx|client)\.({})\s*\.\s*(?:find|create|update|delete|upsert|count|aggregate|groupBy)",
            prisma.iter().map(|(_, a)| esc(a)).collect::<Vec<_>>().join("|")
        ))
        .ok()
    };
    let re_diesel = Regex::new(&format!(r"\b({alt})::(?:table|dsl|columns)\b")).ok();

    // Candidate files: those whose index mentions a table name or alias.
    let mut candidates: HashSet<u32> = HashSet::new();
    for t in &schema.tables {
        for term in std::iter::once(&t.name).chain(t.aliases.iter()) {
            candidates.extend(index.bm25.files_with(&term.to_ascii_lowercase()));
        }
    }
    let defining: HashSet<String> = schema.tables.iter().filter_map(|t| t.source.rsplit_once(':').map(|(f, _)| f.to_string())).collect();
    // ORM identifiers (class / variable names) resolve only in files that import the defining file.
    let mut alias_home: HashMap<String, (usize, u32)> = HashMap::new();
    for (i, t) in schema.tables.iter().enumerate() {
        if let Some((f, _)) = t.source.rsplit_once(':') {
            if let Some(&fid) = index.path_ix.get(f) {
                for a in &t.aliases {
                    if a.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && a.len() >= 3 {
                        alias_home.insert(a.clone(), (i, fid));
                    }
                }
            }
        }
    }
    let re_alias = if alias_home.is_empty() {
        None
    } else {
        Regex::new(&format!(r"\b({})\b", alias_home.keys().map(|a| esc(a)).collect::<Vec<_>>().join("|"))).ok()
    };

    let by_name: HashMap<String, usize> = names.iter().enumerate().map(|(i, n)| (n.to_ascii_lowercase(), i)).collect();
    let mut refs: Vec<Vec<CodeRef>> = vec![Vec::new(); schema.tables.len()];
    let mut ids: Vec<u32> = candidates.into_iter().collect();
    ids.sort();
    for fid in ids {
        let f = &index.files[fid as usize];
        if f.lang.is_none() || defining.contains(&f.path) {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(index.root.join(&f.path)) else { continue };
        let imports: HashSet<u32> = index.file_out[fid as usize].iter().map(|&e| index.file_edges[e as usize].to).collect();
        let line_starts: Vec<usize> = std::iter::once(0).chain(src.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let mut push = |ti: usize, byte: usize, via: &'static str| {
            let line = line_at(&src, byte);
            // Import / use lines name the model without querying it.
            let ls = line_starts[(line as usize - 1).min(line_starts.len() - 1)];
            let text = src[ls..].lines().next().unwrap_or("").trim_start();
            if text.starts_with("import ")
                || text.starts_with("from ")
                || text.starts_with("use ")
                || text.starts_with("pub use ")
                || text.starts_with("export {")
                || text.starts_with("} from")
            {
                return;
            }
            if refs[ti].iter().any(|r: &CodeRef| r.file == f.path && r.line == line) || refs[ti].len() >= 60 {
                return;
            }
            let symbol = index.symbol_at(fid, line).map(|s| index.symbols[s as usize].qualified());
            refs[ti].push(CodeRef { file: f.path.clone(), line, symbol, via });
        };
        for m in re_sql.captures_iter(&src) {
            if let Some(&ti) = by_name.get(&m[1].to_ascii_lowercase()) {
                push(ti, m.get(0).unwrap().start(), "sql");
            }
        }
        if let Some(re) = &re_prisma {
            for m in re.captures_iter(&src) {
                if let Some((ti, _)) = prisma.iter().find(|(_, a)| a == &m[1]) {
                    push(*ti, m.get(0).unwrap().start(), "prisma");
                }
            }
        }
        if let Some(re) = &re_diesel {
            for m in re.captures_iter(&src) {
                if let Some(&ti) = by_name.get(&m[1].to_ascii_lowercase()) {
                    push(ti, m.get(0).unwrap().start(), "diesel");
                }
            }
        }
        if let Some(re) = &re_alias {
            for m in re.captures_iter(&src) {
                if let Some(&(ti, home)) = alias_home.get(&m[1]) {
                    if imports.contains(&home) {
                        push(ti, m.get(0).unwrap().start(), "orm");
                    }
                }
            }
        }
    }
    for (t, r) in schema.tables.iter_mut().zip(refs) {
        t.used_by = r;
    }
}

fn line_at(src: &str, byte: usize) -> u32 {
    src[..byte.min(src.len())].bytes().filter(|b| *b == b'\n').count() as u32 + 1
}
