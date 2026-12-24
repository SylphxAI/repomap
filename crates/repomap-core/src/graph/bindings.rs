//! Resolve each specifier once and retain its range for qualified calls.
use super::resolver::Resolver;
mod reexports;
use crate::parse::FileFacts;
pub(super) use reexports::resolve_reexport;

pub(super) fn enabled() -> bool {
    !matches!(std::env::var("REPOMAP_BINDINGS").as_deref(), Ok("0") | Ok("false") | Ok("off"))
}

/// Keep the centrality graph independent of argument counts and parameter
/// annotations. Only ambiguous calls need another pass for those signals.
pub(super) fn refines(index: &super::Index, facts: &FileFacts) -> bool {
    !facts.bindings.is_empty()
        || facts.calls.iter().any(|call| {
            (call.arity.is_some() || call.receiver_type.is_some()) && index.by_name.get(&call.name).is_some_and(|ids| ids.len() > 1)
        })
}

#[derive(Default)]
pub(super) struct Imports {
    pub files: Vec<u32>,
    ends: Vec<u32>,
}

impl Imports {
    pub fn resolve(resolver: &Resolver, file: u32, facts: &FileFacts, lexical: bool) -> Self {
        let bound = lexical && (!facts.bindings.is_empty() || facts.reexports.iter().any(|e| e.import.is_some()));
        Self::with_slots(resolver, file, facts, bound)
    }
    pub fn with_slots(resolver: &Resolver, file: u32, facts: &FileFacts, bound: bool) -> Self {
        let mut result = Self::default();
        let Some(lang) = facts.lang else { return result };
        if bound {
            result.ends.reserve(facts.imports.len());
        }
        for spec in &facts.imports {
            let local = lang == crate::lang::Lang::Rust
                && spec.split_once("::").is_some_and(|(name, _)| facts.imports.binary_search(&format!("mod:{name}")).is_ok());
            let spec = if local { &format!("self::{spec}") } else { spec };
            let mut ids = resolver.resolve(file, lang, spec);
            if bound {
                ids.sort_unstable();
            }
            result.files.extend(ids.into_iter().filter(|&t| t != file));
            if bound {
                result.ends.push(result.files.len() as u32);
            }
        }
        result
    }

    pub fn files_for(&self, slot: u32) -> &[u32] {
        let slot = slot as usize;
        let Some(end) = self.ends.get(slot) else { return &[] };
        let start = if slot == 0 { 0 } else { self.ends[slot - 1] };
        &self.files[start as usize..*end as usize]
    }
}

#[cfg(test)]
mod tests {
    use crate::{BuildOptions, Index};

    fn edges(files: &[(&str, &str)]) -> Vec<(String, String)> {
        let tmp = tempfile::tempdir().unwrap();
        for &(name, src) in files {
            let file = tmp.path().join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, src).unwrap();
        }
        let idx = Index::build(tmp.path(), &BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let mut found: Vec<_> = idx
            .sym_edges
            .iter()
            .map(|e| {
                let to = &idx.symbols[e.to as usize];
                (idx.symbols[e.from as usize].qualified(), format!("{}#{}", idx.files[to.file as usize].path, to.qualified()))
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn named_alias_wins_over_unrelated_local_and_namespace_wins_over_method() {
        let js = "import { pack as send } from './socket.js';
            import * as wire from './wire.js';
            function pack() {}
            function start() { send(); wire.pack(); }
            function provided(send) { send(); }";
        for ext in ["js", "ts", "tsx"] {
            let found = edges(&[
                (&format!("client.{ext}"), js),
                ("socket.js", "export function pack() {}"),
                ("wire.js", "export function pack() {}\nclass User { pack() {} }"),
            ]);
            assert_eq!(found, [("start".into(), "socket.js#pack".into()), ("start".into(), "wire.js#pack".into())]);
        }
    }

    #[test]
    fn named_external_import_does_not_call_a_local_method() {
        let src = "import { render } from 'external-library';\nfunction check() { render(); }";
        let found = edges(&[("suite.test.tsx", src), ("App.tsx", "export class App { public render() {} }")]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn js_reexports_follow_names_and_skip_ambiguous_stars() {
        let found = edges(&[
            (
                "client.ts",
                "import { push as send, ambiguous, hidden } from './bridge'; function start() { send(); ambiguous(); hidden(); }",
            ),
            ("bridge.ts", "export * from './named'; export * from './other';"),
            ("named.ts", "import { persist as write } from './base'; export { write as push }; export * from './first';"),
            ("base.ts", "export { save as persist } from './store';"),
            ("store.ts", "export const save = () => {};"),
            ("first.ts", "export function ambiguous() {} function hidden() {}"),
            ("other.ts", "export function ambiguous() {} export function save() {}"),
        ]);
        assert_eq!(found, [("start".into(), "store.ts#save".into())]);
    }

    #[test]
    fn js_named_reexports_override_wildcards_and_cycles_terminate() {
        let found = edges(&[
            ("client.js", "import * as mod from './bridge'; function start() { mod.publish(); mod.loop(); }"),
            ("bridge.js", "export { publish } from './owner'; export * from './other'; export { loop } from './cycle';"),
            ("cycle.js", "export { loop } from './bridge';"),
            ("owner.js", "export function publish() {}"),
            ("other.js", "export function publish() {} export function loop() {}"),
        ]);
        assert_eq!(found, [("start".into(), "owner.js#publish".into())]);
    }

    #[test]
    fn relative_python_imports_and_nested_parameter_scopes() {
        let py = "from .repo import (write as commit, read)\nimport lib.codec as codec\n\ndef process():\n    def nested(read):\n        read()\n    read()\n    codec.encode()\n    commit()\n";
        let found = edges(&[
            ("lib/job.py", py),
            ("lib/repo.py", "def write(): pass\ndef read(): pass\ndef encode(): pass\n"),
            ("lib/codec.py", "def encode(): pass\n"),
        ]);
        assert_eq!(
            found,
            [
                ("process".into(), "lib/codec.py#encode".into()),
                ("process".into(), "lib/repo.py#read".into()),
                ("process".into(), "lib/repo.py#write".into()),
            ]
        );
    }

    #[test]
    fn python_import_scopes_and_assignment_time_aliases() {
        let py = r#"from pkg import io as box
from pkg.other import save as submit

def local():
    from pkg.io import save as submit
    publish = submit
    submit = None
    publish()
    submit()

def global_user():
    submit()

def selected():
    from pkg import io as box
    stash = box.save
    box = None
    box.save()
    stash()

def member():
    box.save()

def shadow(box):
    box.save()
"#;
        let found = edges(&[("client.py", py), ("pkg/io.py", "def save(): pass\n"), ("pkg/other.py", "def save(): pass\n")]);
        assert_eq!(
            found,
            [
                ("global_user".into(), "pkg/other.py#save".into()),
                ("local".into(), "pkg/io.py#save".into()),
                ("member".into(), "pkg/io.py#save".into()),
                ("selected".into(), "pkg/io.py#save".into()),
            ]
        );
    }

    #[test]
    fn nested_go_module_resolves_function_values_until_reassigned() {
        let go = r#"package worker
import (
    os "example.net/root/tools/platform"
    "example.net/root/platform"
)
func send() {
    encode := os.Marshal
    encode()
    encode = platform.Format
    encode()
}
func useCallback(Marshal func()) { Marshal() }
"#;
        let found = edges(&[
            ("go.mod", "module example.net/root\n"),
            ("sub/go.mod", "module example.net/root/tools\n"),
            ("sub/platform/m.go", "package platform\nfunc Marshal() {}\n"),
            ("tools/platform/m.go", "package platform\nfunc Marshal() {}\n"),
            ("platform/f.go", "package platform\nfunc Format() {}\n"),
            ("worker/run.go", go),
        ]);
        assert_eq!(found, [("send".into(), "platform/f.go#Format".into()), ("send".into(), "sub/platform/m.go#Marshal".into())]);
    }
    #[test]
    fn scoped_aliases_preserve_origin_across_forwarders() {
        let py = edges(&[
            ("pkg/__init__.py", "from .store import save as commit\n"),
            ("pkg/store.py", "def save(): pass\n"),
            ("other.py", "def commit(): pass\n"),
            ("client.py", "from pkg import commit\ndef caller(): commit()\n"),
        ]);
        assert_eq!(py, [("caller".into(), "pkg/store.py#save".into())]);
        let ts = edges(&[
            ("tsconfig.json", r#"{"compilerOptions":{"baseUrl":".","paths":{"@lib/*":["src/*"]}}}"#),
            ("src/api.ts", "export { save as commit } from './store';"),
            ("src/store.ts", "export function save() {}"),
            ("other.ts", "export function commit() {}"),
            ("client.ts", "import {commit} from '@lib/api'; function caller(){commit();}"),
        ]);
        assert_eq!(ts, [("caller".into(), "src/store.ts#save".into())]);
        let rs = edges(&[
            ("src/lib.rs", "mod store; mod api; use crate::api::commit; fn caller(){commit();}"),
            ("src/api.rs", "pub use crate::store::save as commit;"),
            ("src/store.rs", "pub fn save(){}"),
            ("src/other.rs", "pub fn commit(){}"),
        ]);
        assert_eq!(rs, [("caller".into(), "src/store.rs#save".into())]);
    }
}
