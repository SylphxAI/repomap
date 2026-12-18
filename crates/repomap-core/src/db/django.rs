use super::*;

/// True for `models.py` and for modules inside a `models/` package.
pub(super) fn is_django_models_file(lower: &str) -> bool {
    let name = lower.rsplit('/').next().unwrap_or(lower);
    name == "models.py" || lower.contains("/models/")
}

/// The app label of a models file: the Django app directory it sits in.
fn django_app_label(path: &str) -> String {
    let segs: Vec<&str> = path.split('/').collect();
    match segs.iter().rposition(|s| *s == "models.py" || *s == "models") {
        Some(i) if i > 0 => segs[i - 1].to_string(),
        _ => String::new(),
    }
}

#[derive(Debug, Default, Clone)]
struct DjangoField {
    /// Attribute name (`author`).
    name: String,
    /// Column name: `db_column=`, else the attribute name (`author_id` for a relation).
    column: String,
    /// Field class as written: `CharField`, `ForeignKey`, …
    type_name: String,
    primary_key: bool,
    nullable: bool,
    unique: bool,
    db_index: bool,
    /// Relation target as written: `"auth.User"`, `self`, `settings.AUTH_USER_MODEL` or a class name.
    target: Option<String>,
    to_field: Option<String>,
    /// `ManyToManyField`: this model has no column; Django owns a join table.
    many_to_many: bool,
    /// `through=` model: the join table is a model of its own, so nothing is implied.
    through: Option<String>,
    /// `db_table=` on the join table.
    join_table: Option<String>,
}

/// One `class Meta` body. Every attribute is optional, so a
/// `class Meta(Base.Meta)` chain resolves the way Django's attribute lookup
/// does: the nearest declaration wins.
#[derive(Debug, Default, Clone)]
struct DjangoMeta {
    app_label: Option<String>,
    db_table: Option<String>,
    indexes: Option<Vec<IndexDef>>,
    /// `Meta.constraints`, resolved separately: a model that declares
    /// constraints still inherits its base's `indexes`.
    constraints: Option<Vec<IndexDef>>,
    /// `indexes = [*Base.Meta.indexes, …]` / `indexes.extend(Base.Meta.indexes)`:
    /// the base names spliced in.
    index_splats: Vec<String>,
    constraint_splats: Vec<String>,
    unique_together: Option<Vec<Vec<String>>>,
    index_together: Option<Vec<Vec<String>>>,
}

#[derive(Debug, Default, Clone)]
struct DjangoClass {
    name: String,
    bases: Vec<String>,
    line: u32,
    fields: Vec<DjangoField>,
    /// `class Meta`: `abstract` and `proxy` are never inherited (Django resets
    /// `abstract` before installing an abstract base's Meta).
    has_meta: bool,
    is_abstract: bool,
    proxy: bool,
    /// `class Meta(Base.Meta)`: the `Base` names whose Meta is extended.
    meta_bases: Vec<String>,
    meta: DjangoMeta,
}

/// One Django models file: its path, app label and classes.
pub(super) struct DjangoFile {
    path: String,
    app: String,
    classes: Vec<DjangoClass>,
}

mod syntax;
use syntax::{django_classes, py_name};

pub(super) fn models_file(path: &str, src: &str) -> DjangoFile {
    DjangoFile { path: path.into(), app: django_app_label(&path.to_ascii_lowercase()), classes: django_classes(src) }
}

/// A class is a Django model when a base is `Model` (`models.Model`,
/// `django.db.models.Model`) or another model class in the repository.
fn django_is_model(name: &str, by_name: &HashMap<&str, &DjangoClass>, memo: &mut HashMap<String, bool>, depth: u32) -> bool {
    if depth > 16 {
        return false;
    }
    if let Some(v) = memo.get(name) {
        return *v;
    }
    let Some(c) = by_name.get(name) else { return false };
    memo.insert(name.to_string(), false); // break inheritance cycles
    let ok = c.bases.iter().any(|b| {
        let last = py_name(b);
        // `models.Model`, an abstract base in the repository, or one that comes
        // from a library (`AbstractUser`, `TimeStampedModel`, `BaseModel`).
        last == "Model" || last.starts_with("Abstract") || last.ends_with("Model") || django_is_model(last, by_name, memo, depth + 1)
    });
    memo.insert(name.to_string(), ok);
    ok
}

/// `Meta.db_table`, or Django's default `<app_label>_<modelname lower>`.
/// `%(app_label)s` and `%(class)s` are filled in, as Django does.
fn django_table_name(app: &str, name: &str, db_table: Option<&str>) -> String {
    let lower = name.to_lowercase();
    let table = db_table.filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| {
        if app.is_empty() {
            lower.clone()
        } else {
            format!("{app}_{lower}")
        }
    });
    if table.contains('%') {
        table.replace("%(app_label)s", app).replace("%(class)s", &lower)
    } else {
        table
    }
}

/// Resolution context: every models file in the repository at once, so an
/// abstract base in another app, a class-valued `ForeignKey` and a
/// `"app.Model"` string all land on the right table.
struct DjangoCtx<'a> {
    by_name: HashMap<&'a str, &'a DjangoClass>,
    /// Class name -> is a concrete model (a table).
    concrete: HashMap<String, bool>,
    /// `"Model"` and `"app.Model"` -> table name.
    table_of: HashMap<String, String>,
    auth_user_model: Option<&'a str>,
}

impl<'a> DjangoCtx<'a> {
    fn new(files: &'a [DjangoFile], auth_user_model: Option<&'a str>) -> DjangoCtx<'a> {
        let mut by_name: HashMap<&str, &DjangoClass> = HashMap::new();
        for f in files {
            for c in &f.classes {
                by_name.entry(c.name.as_str()).or_insert(c);
            }
        }
        let mut memo = HashMap::new();
        let mut concrete = HashMap::new();
        for f in files {
            for c in &f.classes {
                let is_model = django_is_model(&c.name, &by_name, &mut memo, 0);
                concrete.insert(c.name.clone(), is_model && !c.is_abstract && !c.proxy);
            }
        }
        let mut table_of: HashMap<String, String> = HashMap::new();
        for f in files {
            for c in &f.classes {
                if !concrete.get(&c.name).copied().unwrap_or(false) {
                    continue;
                }
                let app = c.meta.app_label.clone().unwrap_or_else(|| f.app.clone());
                let table = django_table_name(&app, &c.name, c.meta.db_table.as_deref());
                table_of.entry(format!("{app}.{}", c.name)).or_insert(table.clone());
                table_of.entry(c.name.clone()).or_insert(table);
            }
        }
        DjangoCtx { by_name, concrete, table_of, auth_user_model }
    }

    /// The `class Meta` a model uses: its own, or the nearest base that
    /// declares one (Django's `getattr(cls, "Meta")`).
    fn nearest_meta(&self, c: &'a DjangoClass, depth: u32) -> Option<&'a DjangoClass> {
        if c.has_meta {
            return Some(c);
        }
        if depth > 16 {
            return None;
        }
        for b in &c.bases {
            if let Some(base) = self.by_name.get(py_name(b)) {
                if let Some(m) = self.nearest_meta(base, depth + 1) {
                    return Some(m);
                }
            }
        }
        None
    }

    /// Meta declarations in lookup order: the model's own (or the nearest
    /// base's), then the ones it extends with `class Meta(Base.Meta)`.
    fn meta_chain(&self, c: &'a DjangoClass, out: &mut Vec<&'a DjangoClass>, depth: u32) {
        if depth > 16 {
            return;
        }
        let Some(owner) = self.nearest_meta(c, 0) else { return };
        out.push(owner);
        for b in &owner.meta_bases {
            if let Some(base) = self.by_name.get(py_name(b)) {
                self.meta_chain(base, out, depth + 1);
            }
        }
    }

    /// The Meta attributes a model ends up with: the first declaration of each
    /// wins, like Python attribute lookup on the Meta class.
    fn meta_of(&self, c: &'a DjangoClass) -> DjangoMeta {
        self.meta_at(c, 0)
    }

    fn meta_at(&self, c: &'a DjangoClass, depth: u32) -> DjangoMeta {
        let mut chain: Vec<&DjangoClass> = Vec::new();
        self.meta_chain(c, &mut chain, 0);
        let mut m = DjangoMeta::default();
        for owner in chain {
            let o = &owner.meta;
            if m.app_label.is_none() {
                m.app_label.clone_from(&o.app_label);
            }
            if m.db_table.is_none() {
                m.db_table.clone_from(&o.db_table);
            }
            if m.indexes.is_none() && (o.indexes.is_some() || !o.index_splats.is_empty()) {
                let mut v: Vec<IndexDef> = Vec::new();
                for s in &o.index_splats {
                    if depth > 16 {
                        break;
                    }
                    if let Some(base) = self.by_name.get(py_name(s)) {
                        v.extend(self.meta_at(base, depth + 1).indexes.unwrap_or_default());
                    }
                }
                v.extend(o.indexes.clone().unwrap_or_default());
                m.indexes = Some(v);
            }
            if m.constraints.is_none() && (o.constraints.is_some() || !o.constraint_splats.is_empty()) {
                let mut v: Vec<IndexDef> = Vec::new();
                for s in &o.constraint_splats {
                    if depth > 16 {
                        break;
                    }
                    if let Some(base) = self.by_name.get(py_name(s)) {
                        v.extend(self.meta_at(base, depth + 1).constraints.unwrap_or_default());
                    }
                }
                v.extend(o.constraints.clone().unwrap_or_default());
                m.constraints = Some(v);
            }
            if m.unique_together.is_none() {
                m.unique_together.clone_from(&o.unique_together);
            }
            if m.index_together.is_none() {
                m.index_together.clone_from(&o.index_together);
            }
        }
        m
    }

    /// Model ancestors of `c`, nearest first, resolved through class names.
    fn ancestors(&self, c: &DjangoClass) -> Vec<&'a DjangoClass> {
        let mut out: Vec<&'a DjangoClass> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut stack: Vec<&'a DjangoClass> = c.bases.iter().filter_map(|b| self.by_name.get(py_name(b)).copied()).collect();
        while let Some(p) = stack.pop() {
            if !seen.insert(p.name.as_str()) {
                continue;
            }
            out.push(p);
            stack.extend(p.bases.iter().filter_map(|b| self.by_name.get(py_name(b)).copied()));
        }
        out
    }

    /// Columns of a concrete model: its own fields plus the ones Django copies
    /// from abstract bases (a subclass inherits their columns).
    fn fields(&self, c: &'a DjangoClass) -> Vec<&'a DjangoField> {
        let mut out: Vec<&'a DjangoField> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        self.abstract_fields(c, &mut out, &mut seen, 0);
        for f in &c.fields {
            if seen.insert(f.name.as_str()) {
                out.push(f);
            }
        }
        out
    }

    /// Fields the abstract bases of `c` contribute, deepest base first. A
    /// concrete model ancestor stops the walk: under multi-table inheritance
    /// its columns (including the ones it copied from abstract bases) live in
    /// its own table, which the child reaches through its parent link.
    fn abstract_fields(&self, c: &'a DjangoClass, out: &mut Vec<&'a DjangoField>, seen: &mut HashSet<&'a str>, depth: u32) {
        if depth > 16 {
            return;
        }
        for b in &c.bases {
            let Some(base) = self.by_name.get(py_name(b)) else { continue };
            if base.is_abstract && !self.concrete.get(&base.name).copied().unwrap_or(false) {
                self.abstract_fields(base, out, seen, depth + 1);
                for f in &base.fields {
                    if seen.insert(f.name.as_str()) {
                        out.push(f);
                    }
                }
            }
        }
    }

    /// Concrete model ancestors: multi-table inheritance, where the child's
    /// primary key is a one-to-one link to the parent.
    fn concrete_bases(&self, c: &DjangoClass) -> Vec<&'a DjangoClass> {
        self.ancestors(c).into_iter().filter(|a| self.concrete.get(&a.name).copied().unwrap_or(false)).collect()
    }

    fn table_of_class(&self, name: &str) -> Option<&str> {
        self.table_of.get(name).map(|s| s.as_str())
    }

    /// The table a relation points at: `self`, a class name, `"app.Model"`, or
    /// the `AUTH_USER_MODEL` setting when the repository defines one.
    fn ref_table(&self, own: &str, target: &str) -> String {
        let t = target.trim();
        if t == "self" {
            return own.to_string();
        }
        if t == "settings.AUTH_USER_MODEL" {
            return match self.auth_user_model {
                Some(m) => self.ref_table(own, m),
                None => t.to_string(),
            };
        }
        if let Some((app, model)) = t.rsplit_once('.') {
            // Django's default name for `"app.Model"` when the model is not in this repository.
            return self.table_of_class(t).map(|s| s.to_string()).unwrap_or_else(|| format!("{app}_{}", model.to_lowercase()));
        }
        self.table_of_class(t).map(|s| s.to_string()).unwrap_or_else(|| t.to_string())
    }

    /// Model name a relation target stands for: `"auth.User"` and
    /// `settings.AUTH_USER_MODEL` both end up as `user`.
    fn target_model_name(&self, target: &str) -> String {
        let t = if target.trim() == "settings.AUTH_USER_MODEL" {
            self.auth_user_model.unwrap_or("").to_string()
        } else {
            target.trim().to_string()
        };
        if t.is_empty() || t == "self" {
            return String::new();
        }
        py_name(&t).to_lowercase()
    }

    /// Columns a relation points at: `to_field` (as its column), else the
    /// target's primary key.
    fn ref_columns(&self, own: &'a DjangoClass, target: &str, to_field: Option<&str>) -> Vec<String> {
        let t = if target.trim() == "settings.AUTH_USER_MODEL" { self.auth_user_model.unwrap_or(target) } else { target };
        if let Some(f) = to_field {
            // `to_field="name"` points at the `name` field's column
            // (`db_column="author_name"`).
            if target.trim() == "self" {
                return vec![self.column_of(&self.fields(own), f)];
            }
            if let Some(c) = self.by_name.get(py_name(t)) {
                return vec![self.column_of(&self.fields(c), f)];
            }
            return vec![f.to_string()];
        }
        if target.trim() == "self" {
            return vec![self.pk_column(own)];
        }
        match self.by_name.get(py_name(t)) {
            Some(c) => vec![self.pk_column(c)],
            None => vec!["id".to_string()],
        }
    }

    /// Primary key column of a model: its `primary_key=True` field, else `id`
    /// (or the parent link under multi-table inheritance).
    fn pk_column(&self, c: &DjangoClass) -> String {
        if let Some(f) = self.fields(c).into_iter().find(|f| f.primary_key) {
            return f.column.clone();
        }
        if let Some(p) = self.concrete_bases(c).first() {
            return format!("{}_ptr_id", p.name.to_lowercase());
        }
        "id".to_string()
    }

    /// Field name -> column, for `unique_together` and `index_together`.
    fn column_of(&self, fields: &[&DjangoField], name: &str) -> String {
        fields.iter().find(|f| f.name == name).map(|f| f.column.clone()).unwrap_or_else(|| name.to_string())
    }
}

fn django_file_table(ctx: &DjangoCtx, f: &DjangoFile, c: &DjangoClass) -> String {
    let meta = ctx.meta_of(c);
    let app = meta.app_label.clone().unwrap_or_else(|| f.app.clone());
    django_table_name(&app, &c.name, meta.db_table.as_deref())
}

mod tables;

/// Django tables from one models file (base classes in the same file resolve).
pub fn parse_django(schema: &mut DbSchema, path: &str, src: &str) {
    let file = models_file(path, src);
    django_schema(schema, vec![file], None);
}

/// Django tables from every models file in the repository.
pub(super) fn django_schema(schema: &mut DbSchema, mut files: Vec<DjangoFile>, auth_user_model: Option<&str>) {
    if files.is_empty() {
        return;
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let ctx = DjangoCtx::new(&files, auth_user_model);
    for f in &files {
        for c in &f.classes {
            if ctx.concrete.get(&c.name).copied().unwrap_or(false) {
                tables::django_tables(schema, &ctx, f, c);
            }
        }
    }
}
