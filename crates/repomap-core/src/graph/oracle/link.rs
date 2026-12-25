//! Link directly into reverse rows. A lookup returns one definition, an
//! ambiguity (which blocks fallback), or no evidence in this scope.
use super::*;
use crate::graph::{join, parent_dir};
use crate::parse::CallFact;
mod go;
mod imports;

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Scope<'a> {
    File(usize),
    Nested(usize),
    Package(&'a str, &'a str),
    Global(&'a str),
}
use Scope::*;
const MANY: usize = usize::MAX;
const METHOD: &str = "*";
const TYPE: &str = "#";

type Key<'a> = (Scope<'a>, &'a str, &'a str);
#[derive(Default)]
struct Names<'a> {
    defs: HashMap<Key<'a>, usize>,
    overloads: HashMap<(Key<'a>, usize), usize>,
}
fn insert<K: std::hash::Hash + Eq>(map: &mut HashMap<K, usize>, key: K, id: usize) {
    map.entry(key)
        .and_modify(|v| {
            if *v != id {
                *v = MANY
            }
        })
        .or_insert(id);
}

fn package(unit: &Unit) -> Scope<'_> {
    Package(unit.family, parent_dir(&unit.path))
}

impl<'a> Names<'a> {
    fn build(files: &'a [Unit]) -> Self {
        let mut names = Self::default();
        // Only allocate arity buckets for actual overloads.
        for refine in [false, true] {
            for (i, u) in files.iter().enumerate() {
                for (j, s) in u.facts.symbols.iter().enumerate() {
                    let mut add = |scope, owner| {
                        let key = (scope, owner, s.name.as_str());
                        if !refine {
                            insert(&mut names.defs, key, u.base + j);
                        } else if names.defs.get(&key) == Some(&MANY) {
                            insert(&mut names.overloads, (key, s.arity.unwrap_or(MANY)), u.base + j);
                        }
                    };
                    if let Some(p) = s.parent.filter(|p| u.facts.symbols[*p as usize].kind.is_callable()) {
                        add(Nested(u.base + p as usize), "");
                        continue;
                    }
                    let mut record = |scope| {
                        if s.kind == Kind::Method {
                            add(scope, METHOD);
                            if let Some(owner) = s.owner.as_deref() {
                                add(scope, owner);
                            }
                        } else {
                            add(scope, "");
                            if !s.kind.is_callable() {
                                add(scope, TYPE);
                            }
                        }
                    };
                    record(File(i));
                    if matches!(u.family, "go" | "java" | "c#" | "rust" | "swift" | "kotlin") {
                        record(package(u));
                    }
                    if u.family != "go" {
                        record(Global(u.family));
                    }
                }
            }
        }
        names
    }
    fn get(&self, scope: Scope<'_>, owner: &str, name: &str, arity: Option<usize>) -> Option<usize> {
        let key = (scope, owner, name);
        let id = *self.defs.get(&key)?;
        if id == MANY {
            if let Some(n) = arity {
                if !self.overloads.contains_key(&(key, MANY)) {
                    return Some(self.overloads.get(&(key, n)).copied().unwrap_or(MANY));
                }
            }
        }
        Some(id)
    }
}

struct Links<'a> {
    files: &'a [Unit],
    names: Names<'a>,
    imports: imports::Modules<'a>,
}
impl Links<'_> {
    fn lookup(&self, i: usize, owner: &str, name: &str, arity: Option<usize>) -> Option<usize> {
        let u = &self.files[i];
        let find = |scope| self.names.get(scope, owner, name, arity);
        // Unqualified Go names belong to this package, never to all
        // imported packages. Explicit selectors use their binding instead.
        if u.family == "go" {
            return find(package(u));
        }
        find(File(i))
            .or_else(|| {
                // Bound work for unbound calls in generated barrels. Lexical
                // bindings below always address their import slot directly.
                if self.imports.targets[i].len() > 128 {
                    return None;
                }
                let mut found = None;
                for &scope in self.imports.targets[i].iter().flatten() {
                    if let Some(id) = self.imported(scope, owner, name, arity) {
                        if found.is_some_and(|prev| prev != id) {
                            return Some(MANY);
                        }
                        found = Some(id);
                    }
                }
                found
            })
            .or_else(|| find(package(u)))
            .or_else(|| find(Global(u.family)))
    }

    // Go has no overloads. A unique method name is not evidence: the
    // receiver may be an interface, an imported type or a function field.
    fn go_method(&self, i: usize, path: &str, name: &str) -> Option<usize> {
        let symbol = |owner: &str, key: &str| {
            let id = self.lookup(i, owner, key, None).filter(|&id| id != MANY)?;
            let u = &self.files[self.files.partition_point(|u| u.base <= id) - 1];
            u.facts.symbols.get(id - u.base)
        };
        let mut steps = path.split('.');
        let first = steps.next()?;
        let mut ty = if let Some(func) = first.strip_suffix("()") {
            let def = symbol("", func)?;
            if def.kind.is_callable() {
                def.signature.as_str()
            } else {
                func
            } // conversion
        } else {
            first
        };
        for step in steps {
            if ty.is_empty() {
                return None;
            }
            ty = if step == "[]" {
                // Indexing a named slice selects its element, not the slice's own methods.
                match ty.strip_prefix("[]") {
                    Some(element) => element,
                    None => symbol(TYPE, ty)?.signature.strip_prefix("[]")?,
                }
            } else if let Some(method) = step.strip_suffix("()") {
                &symbol(ty, method)?.signature
            } else {
                symbol(TYPE, ty)?.signature.split_whitespace().find_map(|field| {
                    let (key, value) = field.split_once(':')?;
                    (key == step).then_some(value)
                })?
            };
        }
        if ty.is_empty() {
            return None;
        }
        self.lookup(i, ty, name, None)
    }

    fn resolve(&self, i: usize, k: usize, c: &CallFact) -> Option<usize> {
        let u = &self.files[i];
        let f = &u.facts;
        let name = c.name.as_str();
        if c.heritage {
            return self.lookup(i, TYPE, name, None);
        }
        if let Ok(b) = f.bindings.binary_search_by_key(&(k as u32), |b| b.call) {
            let binding = &f.bindings[b];
            let slot = binding.import? as usize;
            if let Some(scope) = self.imports.targets[i][slot] {
                return self.imported(scope, "", binding.rename.as_deref().unwrap_or(name), c.arity);
            }
            if !binding.submodule {
                return None;
            }
        }
        if u.family == "go" && c.member {
            return self.go_method(i, c.receiver_type.as_deref()?, name);
        }
        let caller = c.from.map(|j| &f.symbols[j as usize]);
        let owner = caller.and_then(|s| s.owner.as_deref());
        if c.member {
            let qual = c.qual.as_deref().unwrap_or_default();
            let explicit = if matches!(qual, "self" | "this" | "cls" | "Self") { owner } else { c.receiver_type.as_deref() };
            if let Some(ty) = explicit {
                return self.lookup(i, ty, name, c.arity);
            }
            if !qual.is_empty() {
                if let Some(id) = self.lookup(i, qual, name, c.arity) {
                    return Some(id);
                }
                if u.family == "rust" {
                    if let Some(scope) = self.imports.rust_module(&u.path, qual) {
                        return self.imported(scope, "", name, c.arity);
                    }
                }
            }
            return self.lookup(i, METHOD, name, c.arity);
        }
        let mut scope = c.from;
        while let Some(p) = scope {
            if let Some(id) = self.names.get(Nested(u.base + p as usize), "", name, c.arity) {
                return Some(id);
            }
            scope = f.symbols[p as usize].parent;
        }
        if matches!(u.family, "java" | "kotlin" | "swift" | "c#" | "c" | "ruby") {
            if let Some(id) = owner.and_then(|o| self.lookup(i, o, name, c.arity)) {
                return Some(id);
            }
        }
        // An ES module cannot see unrelated module locals. Imports with
        // lexical bindings were already handled above.
        if u.family == "js" && !f.imports.is_empty() {
            return self.names.get(File(i), "", name, c.arity);
        }
        self.lookup(i, "", name, c.arity)
    }
}

pub(super) fn link(files: &[Unit], incoming: &mut [Vec<usize>], implementors: &mut [Vec<usize>], mut sites: Option<&mut Sites>) {
    let links = Links { files, names: Names::build(files), imports: imports::Modules::new(files) };
    for (i, u) in files.iter().enumerate() {
        let facts = &u.facts;
        for (k, c) in facts.calls.iter().enumerate() {
            let Some(to) = links.resolve(i, k, c).filter(|&id| id != MANY) else { continue };
            let mut from = c.from;
            if c.heritage {
                if let Some(j) = from.filter(|&j| facts.symbols[j as usize].kind.is_container() && u.family != "rust") {
                    implementors[to].push(u.base + j as usize);
                }
            } else {
                while let Some(j) = from {
                    let s = &facts.symbols[j as usize];
                    if s.kind.is_callable() {
                        break;
                    }
                    from = s.parent;
                }
                if let Some(rows) = &mut sites {
                    rows.entry(to).or_default().push((i, c.line));
                }
                incoming[to].push(u.base + from.map_or(facts.symbols.len(), |j| j as usize));
            }
        }
        for (base, concrete) in &u.impls {
            let ty = |n: &str| links.lookup(i, TYPE, n, None).filter(|&id| id != MANY);
            if let (Some(a), Some(b)) = (ty(base), ty(concrete)) {
                implementors[a].push(b);
            }
        }
    }
    go::implementors(files, &links.names, implementors);
}
