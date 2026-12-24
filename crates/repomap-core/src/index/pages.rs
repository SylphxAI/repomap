//! The search path only needs the definitions it actually ranks. Keep
//! navigation adjacency and per-symbol strings in immutable snapshot pages.
use super::*;
use anyhow::ensure;
use memmap2::Mmap;
use std::ops::{Deref, DerefMut, Range};
use std::sync::{Arc, OnceLock};

#[derive(Default, Serialize, Deserialize)]
pub struct Navigation {
    // Before lexical shadow filtering. None means the public edges are identical.
    pub(crate) broad: Option<(Vec<SymEdge>, Vec<FileEdge>)>,
    pub(crate) forwards: Vec<Option<[u8; 32]>>,
    pub sym_edges: Vec<SymEdge>,
    pub sym_out: Vec<Vec<u32>>,
    pub sym_in: Vec<Vec<u32>>,
    pub imports_raw: Vec<Vec<String>>,
    #[serde(skip)]
    pub by_name: HashMap<String, Vec<u32>>,
    #[serde(skip)]
    pub names_lower: Vec<String>,
    #[serde(skip)]
    pub git: GitInfo,
}

const ROWS: usize = 16;

#[derive(Default)]
pub struct Symbols {
    owned: Vec<Symbol>,
    pages: Option<Box<Pages>>,
}

struct Pages {
    data: Arc<Mmap>,
    nav: Range<usize>,
    count: usize,
    map_counts: OnceLock<(usize, Vec<usize>)>,
    rows: Vec<(Range<usize>, OnceLock<Vec<Symbol>>)>,
}

impl Symbols {
    pub(super) fn owned(owned: Vec<Symbol>) -> Self {
        Self { owned, pages: None }
    }
    pub(super) fn pack(&self, nav: &Navigation) -> Result<Vec<u8>> {
        ensure!(self.pages.is_none(), "cannot republish a mount");
        let mut out = Vec::new();
        let mut put = |part: Vec<u8>| -> Result<()> {
            out.extend(u32::try_from(part.len())?.to_le_bytes());
            out.extend(part);
            Ok(())
        };
        put(postcard::to_stdvec(nav)?)?;
        for page in self.owned.chunks(ROWS) {
            put(postcard::to_stdvec(page)?)?;
        }
        Ok(out)
    }
    pub(super) fn mount(data: Arc<Mmap>, span: Range<usize>, count: usize) -> Result<Self> {
        let mut offset = span.start;
        let mut take = || -> Result<Range<usize>> {
            ensure!(span.end - offset >= 4, "missing metadata page");
            let len = u32::from_le_bytes(data[offset..offset + 4].try_into()?) as usize;
            offset += 4;
            ensure!(len <= span.end - offset, "invalid metadata page length");
            offset += len;
            Ok(offset - len..offset)
        };
        let nav = take()?;
        let mut rows = Vec::new();
        for _ in 0..count.div_ceil(ROWS) {
            rows.push((take()?, OnceLock::new()));
        }
        ensure!(offset == span.end, "unexpected metadata tail");
        Ok(Self { owned: Vec::new(), pages: Some(Box::new(Pages { data, nav, count, rows, map_counts: OnceLock::new() })) })
    }
    pub fn len(&self) -> usize {
        self.pages.as_ref().map_or(self.owned.len(), |p| p.count)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn get(&self, i: usize) -> Option<&Symbol> {
        let Some(p) = &self.pages else { return self.owned.get(i) };
        let (span, slot) = p.rows.get(i / ROWS)?;
        // Only the pinned trusted publisher writes these pages. The loader
        // has checked the schema, content address and every section length.
        slot.get_or_init(|| postcard::from_bytes(&p.data[span.clone()]).expect("corrupt trusted symbol page")).get(i % ROWS)
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Symbol> + DoubleEndedIterator {
        (0..self.len()).map(|i| &self[i])
    }
    pub(crate) fn mapped(&self) -> bool {
        self.pages.is_some()
    }
}
impl std::ops::Index<usize> for Symbols {
    type Output = Symbol;
    #[inline]
    fn index(&self, i: usize) -> &Self::Output {
        if self.pages.is_none() {
            return &self.owned[i];
        }
        self.get(i).expect("symbol index")
    }
}

impl Index {
    // A map needs inbound degrees, not the name table, Git history or all
    // symbol pages. Cache only counts on a mount, keeping the wire format.
    pub(crate) fn map_counts(&self, ids: &[u32]) -> (usize, Vec<usize>) {
        if let Some(nav) = self.navigation.get() {
            return (nav.sym_edges.len(), ids.iter().map(|&i| nav.sym_in[i as usize].len()).collect());
        }
        let pages = self.symbols.pages.as_ref().expect("missing navigation");
        let (total, degrees) = pages.map_counts.get_or_init(|| {
            let nav: Navigation = postcard::from_bytes(&pages.data[pages.nav.clone()]).expect("corrupt trusted navigation");
            (nav.sym_edges.len(), nav.sym_in.iter().map(Vec::len).collect())
        });
        (*total, ids.iter().map(|&i| degrees[i as usize]).collect())
    }

    // The base is consumed only as the source of edges when rebinding.
    // Query-only name tables and Git metadata belong to the new live index.
    pub(super) fn prior_edges(self) -> Result<Self> {
        let pages = self.symbols.pages.as_ref().context("missing immutable symbol pages")?;
        let edges = postcard::from_bytes(&pages.data[pages.nav.clone()])?;
        self.navigation.get_or_init(|| edges);
        Ok(self)
    }
}

impl Deref for Index {
    type Target = Navigation;
    fn deref(&self) -> &Navigation {
        self.navigation.get_or_init(|| {
            let p = self.symbols.pages.as_ref().expect("missing navigation");
            let mut nav: Navigation = postcard::from_bytes(&p.data[p.nav.clone()]).expect("corrupt trusted navigation");
            nav.names_lower.reserve_exact(self.symbols.len());
            for (i, s) in self.symbols.iter().enumerate() {
                nav.by_name.entry(s.name.clone()).or_default().push(i as u32);
                nav.names_lower.push(s.name.to_ascii_lowercase());
            }
            nav.git = git_info(&self.root);
            nav
        })
    }
}
impl DerefMut for Index {
    fn deref_mut(&mut self) -> &mut Navigation {
        let _ = self.deref();
        self.navigation.get_mut().unwrap()
    }
}
