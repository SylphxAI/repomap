//! The mapped vocabulary is a sorted offset table, UTF-8 key arena, then
//! aligned posting arrays. The same scoring loop consumes both representations.
use super::*;
use anyhow::{ensure, Result};
use memmap2::Mmap;
use std::{ops::Range, sync::Arc};

pub(super) struct Packed {
    map: Arc<Mmap>,
    span: Range<usize>,
    terms: usize,
}

impl Packed {
    pub(super) fn count(&self) -> usize {
        self.terms
    }
    fn get(&self, term: &str) -> Option<&[[u32; 2]]> {
        let b = &self.map[self.span.clone()];
        let rows: &[[u32; 4]] = bytemuck::cast_slice(&b[..16 * self.terms]);
        let id = rows.binary_search_by(|&[start, end, _, _]| b[start as usize..end as usize].cmp(term.as_bytes())).ok()?;
        let [_, _, start, end] = rows[id];
        Some(bytemuck::cast_slice(&b[start as usize..end as usize]))
    }
}

impl Bm25 {
    pub(super) fn list(&self, term: &str) -> Option<&[[u32; 2]]> {
        match &self.mapped {
            Some(m) => m.get(term),
            None => self.postings.get(term).map(Vec::as_slice),
        }
    }
    pub(crate) fn pack(&self) -> Result<Vec<u8>> {
        ensure!(self.mapped.is_none(), "cannot re-export a mounted base");
        let mut keys = self.postings.keys().collect::<Vec<_>>();
        keys.sort_unstable();
        let mut data = vec![0; 16 * keys.len()];
        let mut entries = Vec::with_capacity(keys.len());
        for k in &keys {
            let start = u32::try_from(data.len())?;
            data.extend_from_slice(k.as_bytes());
            entries.push([start, u32::try_from(data.len())?, 0, 0]);
        }
        data.resize(data.len().next_multiple_of(8), 0);
        for (key, entry) in keys.into_iter().zip(&mut entries) {
            entry[2] = u32::try_from(data.len())?;
            data.extend_from_slice(bytemuck::cast_slice(&self.postings[key]));
            entry[3] = u32::try_from(data.len())?;
        }
        data[..16 * entries.len()].copy_from_slice(bytemuck::cast_slice(&entries));
        Ok(data)
    }
    pub(crate) fn mount(&mut self, map: Arc<Mmap>, span: Range<usize>, terms: usize) -> Result<()> {
        ensure!(span.start.is_multiple_of(8) && span.len() >= terms.saturating_mul(16), "invalid posting section");
        let b = &map[span.clone()];
        let rows: &[[u32; 4]] = bytemuck::cast_slice(&b[..16 * terms]);
        for &[a, z, p, q] in rows {
            ensure!(a <= z && z <= p && p <= q && q as usize <= b.len() && p % 8 == 0 && q % 8 == 0, "invalid term offsets");
        }
        self.mapped = Some(Packed { map, span, terms });
        Ok(())
    }
}
