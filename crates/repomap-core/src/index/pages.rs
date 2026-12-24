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

type Page = (Range<usize>, OnceLock<Box<[Slot]>>);

struct Pages {
    data: Arc<Mmap>,
    nav: Range<usize>,
    count: usize,
    map_counts: OnceLock<(usize, Vec<usize>)>,
    rows: Vec<Page>,
}

// A lookup used to materialize all 16 definitions (and their strings) per
// process. Keep the existing wire format. Walk the variable-length records
// once with borrowed strings, and own only definitions actually requested.
struct Slot {
    offset: usize,
    value: OnceLock<Box<Symbol>>,
}

fn directory(page: &[u8]) -> postcard::Result<Box<[Slot]>> {
    // Same field order and types as Symbol, with strings borrowed from page.
    type View<'a> = (Option<usize>, Range<usize>, &'a str, Kind, u32, u32, u32, Option<&'a str>, Option<u32>, &'a str);
    let (count, mut rest) = postcard::take_from_bytes::<usize>(page)?;
    if !(1..=ROWS).contains(&count) {
        return Err(postcard::Error::DeserializeBadEncoding);
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        entries.push(Slot { offset: page.len() - rest.len(), value: OnceLock::new() });
        (_, rest) = postcard::take_from_bytes::<View<'_>>(rest)?;
    }
    Ok(entries.into_boxed_slice())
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
        let mut rows = Vec::with_capacity(count.div_ceil(ROWS));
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
        let page = &p.data[span.clone()];
        let entry = slot.get_or_init(|| directory(page).expect("corrupt trusted symbol page")).get(i % ROWS)?;
        Some(entry.value.get_or_init(|| Box::new(postcard::from_bytes(&page[entry.offset..]).expect("corrupt trusted symbol"))))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mounted_symbols_only_own_requested_rows_and_round_trip_the_wire_format() {
        let source = Symbols::owned(
            (0..ROWS + 3)
                .map(|i| Symbol {
                    arity: i.checked_sub(1),
                    bytes: i..5000 + i,
                    name: format!("π{i}"),
                    kind: Kind::Method,
                    file: i as u32,
                    start: 5,
                    end: 130,
                    owner: (i % 2 == 0).then(|| "Container".to_owned()),
                    parent: (i > 0).then_some(0),
                    signature: "text".repeat(i * 5),
                })
                .collect(),
        );
        let bytes = source.pack(&Navigation::default()).unwrap();
        let mut map = memmap2::MmapMut::map_anon(bytes.len()).unwrap();
        map.copy_from_slice(&bytes);
        let mounted = Symbols::mount(Arc::new(map.make_read_only().unwrap()), 0..bytes.len(), source.len()).unwrap();
        assert_eq!(mounted[ROWS - 1].name, source[ROWS - 1].name);
        let rows = &mounted.pages.as_ref().unwrap().rows;
        assert_eq!(rows[0].1.get().unwrap().iter().filter(|s| s.value.get().is_some()).count(), 1);
        assert!(rows[1].1.get().is_none());
        assert!(mounted.get(source.len()).is_none());
        for (lhs, rhs) in mounted.iter().zip(source.iter()).rev() {
            assert_eq!(postcard::to_stdvec(lhs).unwrap(), postcard::to_stdvec(rhs).unwrap());
        }
    }
}
