//! A Go oracle query asks for *local* defined types T that implement an
//! interface as T or *T. The latter method set already includes the former.
use super::*;

type Interface<'a> = (usize, &'a [(String, String)]);
type Method<'a> = (&'a str, &'a str);
type Set<'a> = HashMap<&'a str, &'a str>;

#[derive(Default)]
struct MethodSets<'a> {
    concrete: HashMap<&'a str, usize>,
    interfaces: HashMap<&'a str, Interface<'a>>,
    direct: HashMap<&'a str, Vec<Method<'a>>>,
    embeds: HashMap<&'a str, Vec<&'a str>>,
    uses: HashMap<&'a str, HashSet<&'a str>>,
}

impl<'a> MethodSets<'a> {
    fn requirements(&self, interface: &'a str) -> Option<Set<'a>> {
        let mut required = Set::new();
        let mut pending = vec![interface];
        let mut seen = HashSet::new();
        let mut external = false;
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty) {
                continue;
            }
            for (name, sig) in self.interfaces.get(ty)?.1 {
                if !sig.is_empty() {
                    required.insert(name, sig);
                } else if name.contains('.') {
                    external = true;
                } else if name == "error" {
                    required.insert("Error", "()(string)");
                } else if name != "any" {
                    pending.push(name);
                }
            }
        }
        // Imported interfaces aren't necessarily staged. Require the known
        // signatures and any additional method names observed on parameters
        // of this type. Don't ignore an import if there's no such evidence.
        if external {
            let explicit = required.len();
            for ty in seen {
                for name in self.uses.get(ty).into_iter().flatten() {
                    required.entry(name).or_insert("");
                }
            }
            if required.len() == explicit {
                return None;
            }
        }
        Some(required)
    }

    // Go selector lookup is breadth first. A field or method shadows deeper
    // matches, and two paths at the same depth cancel even if signatures agree.
    fn promoted(&self, owner: &'a str) -> Set<'a> {
        if !self.embeds.contains_key(owner) {
            return self.direct.get(owner).into_iter().flatten().copied().collect();
        }
        let mut layer = HashMap::from([(owner, false)]);
        let mut visited = HashSet::new();
        let mut result = Set::new();
        while !layer.is_empty() {
            visited.extend(layer.keys().copied());
            let mut next = HashMap::new();
            let mut here = Set::new();
            for (ty, ambiguous) in layer {
                for &(name, sig) in self.direct.get(ty).into_iter().flatten() {
                    here.entry(name).and_modify(|s| *s = "").or_insert(if ambiguous { "" } else { sig });
                }
                for &base in self.embeds.get(ty).into_iter().flatten() {
                    if !visited.contains(base) {
                        next.entry(base).and_modify(|v| *v = true).or_insert(ambiguous);
                    }
                }
            }
            for (name, sig) in here {
                result.entry(name).or_insert(sig);
            }
            layer = next;
        }
        result
    }

    fn link(mut self, rows: &mut [Vec<usize>]) {
        if self.interfaces.is_empty() {
            return;
        }
        let mut queries = Vec::new();
        for (&name, &(id, _)) in &self.interfaces {
            let Some(required) = self.requirements(name) else { continue };
            // A struct may also embed the interface itself.
            self.direct.insert(name, required.iter().map(|(&n, &s)| (n, s)).collect());
            if required.is_empty() {
                rows[id].extend(self.concrete.values().copied().filter(|&x| x != MANY));
            } else {
                queries.push((id, required));
            }
        }
        if queries.is_empty() {
            return;
        }
        // Start each intersection with the rarest method name in this package.
        let mut index: HashMap<&str, HashMap<usize, &str>> = HashMap::new();
        for (&ty, &target) in &self.concrete {
            if target == MANY {
                continue;
            }
            for (name, sig) in self.promoted(ty) {
                if !sig.is_empty() {
                    index.entry(name).or_default().insert(target, sig);
                }
            }
        }
        for (id, required) in queries {
            let Some(lists) = required.iter().map(|(&name, &sig)| Some((index.get(name)?, sig))).collect::<Option<Vec<_>>>() else {
                continue;
            };
            let Some((shortest, _)) = lists.iter().min_by_key(|(list, _)| list.len()) else { continue };
            for &target in shortest.keys() {
                if lists.iter().all(|(list, sig)| list.get(&target).is_some_and(|s| sig.is_empty() || sig == s)) {
                    rows[id].push(target);
                }
            }
        }
    }
}

pub(super) fn implementors(files: &[Unit], names: &Names<'_>, rows: &mut [Vec<usize>]) {
    let mut packages = HashMap::new();
    for (i, u) in files.iter().enumerate() {
        let Some(go) = &u.facts.go else { continue };
        let pkg = packages.entry((parent_dir(&u.path), &go.package)).or_insert_with(MethodSets::default);
        for (j, s) in u.facts.symbols.iter().enumerate() {
            if s.parent.is_none() && matches!(s.kind, Kind::Type | Kind::Struct) {
                insert(&mut pkg.concrete, &s.name, u.base + j);
            }
        }
        for (name, entries) in &go.requirements {
            let Some(id) = names.get(File(i), TYPE, name, None).filter(|&id| id != MANY) else { continue };
            if u.facts.symbols[id - u.base].kind == Kind::Struct {
                for (field, embedded) in entries {
                    pkg.direct.entry(name).or_default().push((field, ""));
                    if !embedded.is_empty() {
                        pkg.embeds.entry(name).or_default().push(embedded);
                    }
                }
            } else {
                pkg.concrete.remove(name.as_str()); // e.g. type Message any
                pkg.interfaces.insert(name, (id, entries));
            }
        }
        for (ty, method, sig) in &go.methods {
            pkg.direct.entry(ty).or_default().push((method, sig));
        }
        for call in &u.facts.calls {
            if let Some(ty) = call.receiver_type.as_deref() {
                pkg.uses.entry(ty).or_default().insert(&call.name);
            }
        }
    }
    for pkg in packages.into_values() {
        pkg.link(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn implementations(sources: &[(&str, &str)], query: &str) -> Vec<String> {
        let mut files = Vec::new();
        let mut symbols = Vec::new();
        for &(path, src) in sources {
            let facts = crate::parse::oracle_facts(Lang::Go, src, &mut Vec::new());
            let base = symbols.len();
            symbols.extend(facts.symbols.iter().map(|s| s.name.clone()));
            files.push(Unit { path: path.into(), family: "go", facts, base, impls: vec![] });
        }
        let mut rows = vec![vec![]; symbols.len()];
        implementors(&files, &Names::build(&files), &mut rows);
        let mut found: Vec<_> = rows[symbols.iter().position(|s| s == query).unwrap()].iter().map(|&i| symbols[i].clone()).collect();
        found.sort();
        found
    }

    #[test]
    fn embedded_requirements_and_promoted_selectors() {
        let sources = [
            ("api.go", "package p\ntype Read interface { Get(*pkg.Key, ...[]byte) (v map[string]*Item, ok bool) }\ntype Store interface { Read; Sync() }\n"),
            ("db.go", r#"package p
type DB struct{}
func (*DB) Get(k *pkg.Key, args ...[] /*value*/ uint8) (map[string] *Item, bool) { panic(0) }
type Cache struct { *DB }
func (Cache) Sync() {}
type Proxy struct { Store }
type Wrong struct { Cache }
func (Wrong) Get(*pkg.Key, [][]byte) (map[string]*Item, bool) { panic(0) }
type Blocked struct { Cache; Sync int }
type Conflict struct { Cache; Proxy }
"#),
            ("other.go", "package p_test\ntype External struct { Store }\n"),
            ("sub/other.go", "package p\ntype Remote struct { Store }\n"),
        ];
        assert_eq!(implementations(&sources, "Store"), ["Cache", "Proxy"]);
    }

    #[test]
    fn imported_requirements_need_evidence_and_local_implementations() {
        let sources = [
            ("api.go", "package p\ntype S interface{ pkg.Base; Save() }\nfunc call(s S){ s.Check() }\n"),
            ("db.go", "package p\ntype T int\nfunc (T) Save(){}\nfunc (T) Check(){}\ntype Partial int\nfunc (Partial) Save(){}\n"),
            ("test.go", "package p_test\ntype U int\nfunc (U) Save(){}\nfunc (U) Check(){}\n"),
            ("v/db.go", "package p\ntype V int\nfunc (V) Save(){}\nfunc (V) Check(){}\n"),
        ];
        assert_eq!(implementations(&sources, "S"), ["T"]);
    }

    #[test]
    fn any_includes_only_concrete_package_definitions() {
        let sources = [
            ("api.go", "package p\ntype Item any\ntype Other interface{}\ntype Constraint interface{~int}\ntype Alias = int\n"),
            ("types.go", "package p\ntype Scalar int\ntype Pair struct{}\nfunc local(){type Hidden int}\n"),
            ("other.go", "package p_test\ntype OtherPackage int\n"),
            ("sub/other.go", "package p\ntype Remote int\n"),
        ];
        for query in ["Item", "Other"] {
            assert_eq!(implementations(&sources, query), ["Pair", "Scalar"]);
        }
        assert!(implementations(&sources, "Constraint").is_empty());
    }
}
