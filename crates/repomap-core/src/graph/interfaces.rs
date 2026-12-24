//! Resolve direct Go interface calls where the package supplies an explicit
//! method set. Do not turn this into a whole-program dispatch claim.
use super::*;
type Key<'a> = (&'a str, &'a str, &'a str);
#[derive(Default)]
pub(super) struct Interfaces<'a> {
    facts: &'a [&'a FileFacts],
    requirements: HashMap<Key<'a>, &'a [(String, String)]>,
    methods: HashMap<Key<'a>, Vec<(&'a str, &'a str)>>,
}
impl<'a> Interfaces<'a> {
    pub fn new(index: &'a Index, facts: &'a [&FileFacts]) -> Self {
        let mut result = Self { facts, ..Default::default() };
        for (entry, file) in index.files.iter().zip(facts) {
            let Some(go) = file.go.as_ref() else { continue };
            let root = parent_dir(&entry.path);
            for (name, required) in &go.requirements {
                result.requirements.entry((root, &go.package, name)).and_modify(|r| *r = &[]).or_insert(required);
            }
            for (owner, name, sig) in &go.methods {
                result.methods.entry((root, &go.package, owner)).or_default().push((name, sig));
            }
        }
        result
    }
    pub fn satisfies(&self, dir: &str, facts: &FileFacts, ty: &str, id: Option<&str>, method: &str) -> bool {
        let Some(go) = &facts.go else { return false };
        let Some(owner) = id else { return false };
        let Some(required) = self.requirements.get(&(dir, &go.package, ty)) else { return false };
        let Some(set) = self.methods.get(&(dir, &go.package, owner)) else { return false };
        required.iter().any(|(k, _)| k == method) && required.iter().all(|(k, s)| set.contains(&(k, s)))
    }
    pub fn refine(
        &self,
        index: &Index,
        i: usize,
        c: &crate::parse::CallFact,
        unbound: bool,
        cands: &mut Vec<u32>,
        imported: impl Fn(usize) -> bool,
    ) {
        let entry = &index.files[i];
        let dir = parent_dir(&entry.path);
        let same_package = matches!(entry.lang, Some(Lang::Go | Lang::Java | Lang::Rust | Lang::Kotlin | Lang::Swift | Lang::CSharp));
        if let Some(ty) = c.receiver_type.as_deref().filter(|_| unbound) {
            prefer(cands, |s| {
                let symbol = &index.symbols[*s as usize];
                let target = symbol.file as usize;
                let visible = target == i || imported(target) || (same_package && parent_dir(&index.files[target].path) == dir);
                let owner = symbol.owner.as_deref();
                let implements = entry.lang == Some(Lang::Go)
                    && parent_dir(&index.files[target].path) == dir
                    && self.facts[i].go.as_ref().zip(self.facts[target].go.as_ref()).is_some_and(|(a, b)| a.package == b.package)
                    && self.satisfies(dir, self.facts[target], ty, owner, &c.name);
                visible && index.files[target].lang == entry.lang && (owner == Some(ty) || implements)
            });
        }
        // A fixed argument count can distinguish overloads. If a
        // definition has defaults, splats or unknown form, retain it.
        if let Some(n) = c.arity.filter(|_| cands.len() > 1) {
            let arity = |s: &u32| index.symbols[*s as usize].arity;
            if cands.iter().any(|s| arity(s) == Some(n)) {
                cands.retain(|s| arity(s).is_none_or(|v| v == n));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{BuildOptions, Index};
    fn destinations(index: &Index) -> Vec<String> {
        index
            .sym_edges
            .iter()
            .filter(|e| index.symbols[e.from as usize].name == "invoke")
            .map(|e| index.symbols[e.to as usize].qualified())
            .collect()
    }
    #[test]
    fn go_requires_the_whole_method_set_and_invalidates_changed_signatures() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let options = BuildOptions { use_cache: false, ..Default::default() };
        std::fs::write(
            root.join("client.go"),
            r#"package demo
type Writer interface { Send(n int) string; Reset() }
func invoke(w Writer) { w.Send(1) }
"#,
        )
        .unwrap();
        let change = |name: &str| {
            std::fs::write(
                root.join("impl.go"),
                format!(
                    r#"package demo
type Left struct{{}}
type Right struct{{}}
type Other struct{{}}
func (x Left) Send(v int) string {{return ""}}
func (x Right) Send(v int) string {{return ""}}
func (x Other) Send(v int) int {{return v}}
func (x Other) Reset(){{}}
func (x {name}) Reset(){{}}
"#
                ),
            )
            .unwrap()
        };
        std::fs::create_dir(root.join("outside")).unwrap();
        std::fs::write(root.join("outside/other.go"), "package other\nfunc Other(){}").unwrap();
        change("Right");
        let before = Index::build(root, &options).unwrap();
        assert_eq!(destinations(&before), ["Right.Send"]);
        change("Left");
        let after = Index::refresh(root, &options, Some(&before)).unwrap();
        assert_eq!(destinations(&after), ["Left.Send"]);
        assert_eq!(after.stats.relinked_graph_rows, 2);
        assert_eq!(after.stats.reused_graph_rows, 1);
    }
    #[test]
    fn quoted_forward_annotations_exclude_dynamic_expressions() {
        let tmp = tempfile::tempdir().unwrap();
        let options = BuildOptions { use_cache: false, ..Default::default() };
        for (annotation, count) in [("'Right'", 1), ("\"Right\"", 1), ("'Right | Left'", 2), ("'pkg.Right'", 2)] {
            std::fs::write(
                tmp.path().join("unit.py"),
                format!(
                    "class Left:\n    def send(self): pass\nclass Right:\n    def send(self): pass\ndef invoke(x:{annotation}): x.send()\n"
                ),
            )
            .unwrap();
            let idx = Index::build(tmp.path(), &options).unwrap();
            let targets = destinations(&idx);
            assert_eq!(targets.len(), count);
            assert!(targets.contains(&"Right.send".into()));
        }
    }
    #[test]
    fn rust_plain_use_follows_a_declared_module() {
        let tmp = tempfile::tempdir().unwrap();
        for (file, src) in [
            ("lib.rs", "mod api; use api::publish; fn invoke(){publish();}"),
            ("api.rs", "mod inner; pub use self::inner::emit as publish;"),
            ("api/inner.rs", "pub fn emit(){}"),
        ] {
            let p = tmp.path().join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, src).unwrap();
        }
        let idx = Index::build(tmp.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        assert_eq!(destinations(&idx), ["emit"]);
    }
}
