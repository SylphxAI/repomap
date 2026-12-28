//! File role is deliberately broad for search. Test targets need evidence of
//! discovery as well, since support code often shares the same directory.
use super::*;
use crate::index::FileEntry;
use crate::lang::Lang;

impl Index {
    pub(super) fn test_target(&self, file: &FileEntry) -> bool {
        if !file.is_test {
            return false;
        }
        if file.lang != Some(Lang::Python) {
            return true;
        }
        let name = file.path.rsplit('/').next().unwrap_or_default();
        if !name.ends_with(".py") {
            return false;
        }
        name.starts_with("test_")
            || name.ends_with("_test.py")
            || matches!(name, "test.py" | "tests.py")
            || (file.sym_start..file.sym_end).any(|i| {
                let symbol = &self.symbols[i as usize];
                symbol.kind.is_callable() && (symbol.name.starts_with("test_") || symbol.name == "load_tests")
            })
    }

    /// Module-level tests (e.g. anonymous test callbacks) can have an
    /// import but no caller symbol. Only cross into test files here.
    pub(super) fn test_importers(&self, file: u32) -> impl Iterator<Item = u32> + '_ {
        self.file_in[file as usize].iter().filter_map(|&e| {
            let edge = &self.file_edges[e as usize];
            (edge.imports > 0 && self.files[edge.from as usize].is_test).then_some(edge.from)
        })
    }

    /// Walk through Python test helpers to their importing tests. Keep
    /// helpers in the impact graph even when omitted from the run list.
    pub(super) fn test_consumers(&self, files: impl Iterator<Item = u32>) -> Vec<String> {
        let mut pending: Vec<_> = files.filter(|&i| self.files[i as usize].is_test).collect();
        let mut seen = HashSet::new();
        let mut tests = Vec::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let file = &self.files[id as usize];
            if self.test_target(file) {
                tests.push(file.path.clone());
            } else if file.lang == Some(Lang::Python) {
                for &e in &self.file_in[id as usize] {
                    let from = self.file_edges[e as usize].from;
                    if self.files[from as usize].is_test {
                        pending.push(from);
                    }
                }
            }
        }
        tests.sort();
        tests
    }
}

#[cfg(test)]
mod checks {
    use super::*;

    #[test]
    fn selection_follows_helpers_through_a_cycle_and_keeps_custom_test_modules() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("tests");
        std::fs::create_dir(&dir).unwrap();
        for (name, src) in [
            ("support.py", "from . import data\ndef adapt(): return 42\n"),
            ("data.py", "from . import support\n"),
            ("test_case.py", "from .support import adapt\ndef test_ok(): assert adapt()\n"),
            ("behavior.py", "from .support import adapt\nclass Suite:\n    def test_extra(self): assert adapt()\n"),
            ("types.pyi", "def test_unused(): ...\n"),
        ] {
            std::fs::write(dir.join(name), src).unwrap();
        }
        let index = Index::build(tmp.path(), &crate::BuildOptions { use_cache: false, ..Default::default() }).unwrap();
        let expected = ["tests/behavior.py", "tests/test_case.py"];
        assert_eq!(index.test_consumers(std::iter::once(index.path_ix["tests/support.py"])), expected);
        assert!(!index.test_target(&index.files[index.path_ix["tests/types.pyi"] as usize]));
        let result = index.impact(&["tests/support.py".into()], &ImpactOptions::default()).unwrap();
        assert_eq!(result.tests, expected);
    }
}
