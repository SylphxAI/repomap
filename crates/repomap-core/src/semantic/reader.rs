//! Mounted indexes already contain document vectors. Keep the vocabulary
//! and row scales, read only the query weights, and fall back to the original
//! model for Unicode normalization and for indexing dirty source.
use super::{embed, Mutex, OnceLock, Vec8, SPEC};
use anyhow::{ensure, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub struct Model {
    normal: OnceLock<Option<embed::Model>>,
    query: Option<Reader>,
}

impl Model {
    pub(super) fn load() -> Result<Self> {
        if std::env::var_os("REPOMAP_BASE").is_some() {
            if let Ok(query) = Reader::open(&embed::models_dir().join(SPEC.id)) {
                return Ok(Self { normal: OnceLock::new(), query: Some(query) });
            }
        }
        Ok(Self { normal: Some(embed::Model::load(&SPEC)?).into(), query: None })
    }
    fn full(&self) -> Option<&embed::Model> {
        self.normal.get_or_init(|| embed::Model::load(&SPEC).ok()).as_ref()
    }
    pub fn dims(&self) -> usize {
        self.query.as_ref().map_or_else(|| self.full().map_or(0, embed::Model::dims), |r| r.dims)
    }
    pub fn embed8(&self, text: &str) -> Option<Vec8> {
        self.full()?.embed8(text)
    }
    pub fn embed(&self, text: &str) -> Option<Vec<f32>> {
        if let Some(r) = &self.query {
            if text.is_ascii() && self.normal.get().is_none() {
                if let Ok(v) = r.embed(text) {
                    return v;
                }
            }
        }
        self.full()?.embed(text)
    }
}

struct Reader {
    weights: Mutex<File>,
    scales: Vec<f32>,
    vocabulary: String,
    offsets: Vec<u32>,
    table: Vec<u32>,
    dims: usize,
    cut: usize,
}

fn slot(bytes: &[u8], continuation: bool) -> usize {
    bytes.iter().fold(usize::from(continuation), |h, &b| h.wrapping_mul(16777619) ^ b as usize)
}

impl Reader {
    fn open(dir: &Path) -> Result<Self> {
        let mut file = File::open(dir.join("model.q8"))?;
        let mut head = [0; 8];
        file.read_exact(&mut head)?;
        let rows = u32::from_le_bytes(head[..4].try_into()?) as usize;
        let dims = u32::from_le_bytes(head[4..].try_into()?) as usize;
        ensure!(
            (1..=1_000_000).contains(&rows) && dims == 256 && file.metadata()?.len() == 8 + rows as u64 * 260,
            "invalid model dimensions"
        );
        let mut scales = vec![0f32; rows];
        file.read_exact(bytemuck::cast_slice_mut(&mut scales))?;
        for s in &mut scales {
            *s = f32::from_le_bytes(s.to_ne_bytes());
        }
        let vocabulary = std::fs::read_to_string(dir.join("vocab.txt"))?;
        ensure!(vocabulary.len() < u32::MAX as usize, "oversize vocabulary");
        let mut offsets = Vec::with_capacity(rows + 1);
        let mut lengths = Vec::with_capacity(rows);
        let mut table = vec![u32::MAX; (2 * rows).next_power_of_two()];
        let mut offset = 0;
        for (i, word) in vocabulary.split('\n').enumerate() {
            ensure!(i < rows, "too many pieces");
            offsets.push(offset);
            offset += word.len() as u32 + 1;
            lengths.push(word.chars().count());
            let suffix = word.strip_prefix("##").filter(|s| !s.is_empty());
            let mut at = slot(suffix.unwrap_or(word).as_bytes(), suffix.is_some()) & (table.len() - 1);
            while table[at] != u32::MAX {
                at = (at + 1) & (table.len() - 1);
            }
            table[at] = i as u32;
        }
        ensure!(lengths.len() == rows, "missing vocabulary rows");
        offsets.push(offset);
        lengths.sort_unstable();
        let median = (lengths[rows / 2] + lengths[(rows - 1) / 2]) / 2;
        Ok(Self { weights: Mutex::new(file), scales, vocabulary, offsets, table, dims, cut: embed::MAX_TOKENS * median.max(1) })
    }
    fn lookup(&self, piece: &[u8], suffix: bool) -> Option<u32> {
        let mut at = slot(piece, suffix) & (self.table.len() - 1);
        let mut hit = None;
        while self.table[at] != u32::MAX {
            let id = self.table[at] as usize;
            let raw = &self.vocabulary.as_bytes()[self.offsets[id] as usize..self.offsets[id + 1] as usize - 1];
            let cont = raw.strip_prefix(b"##").filter(|s| !s.is_empty());
            if cont.is_some() == suffix && cont.unwrap_or(raw) == piece {
                hit = Some(id as u32);
            }
            at = (at + 1) & (self.table.len() - 1);
        }
        hit
    }
    fn word(&self, word: &[u8], ids: &mut Vec<u32>) {
        if word.len() > 100 {
            return;
        }
        let prior = ids.len();
        let mut start = 0;
        while start < word.len() {
            let Some((end, id)) =
                (start + 1..=word.len()).rev().find_map(|end| self.lookup(&word[start..end], start > 0).map(|id| (end, id)))
            else {
                ids.truncate(prior);
                return;
            };
            ids.push(id);
            start = end;
        }
    }
    fn tokenize(&self, text: &str) -> Vec<u32> {
        let mut ids = Vec::new();
        let mut word = Vec::new();
        for c in text.bytes().take(self.cut) {
            if c.is_ascii_punctuation() || (c as char).is_whitespace() {
                self.word(&word, &mut ids);
                word.clear();
                if c.is_ascii_punctuation() {
                    self.word(&[c], &mut ids);
                }
            } else if !c.is_ascii_control() {
                word.push(c.to_ascii_lowercase());
            }
            if ids.len() >= embed::MAX_TOKENS {
                break;
            }
        }
        self.word(&word, &mut ids);
        ids.truncate(embed::MAX_TOKENS);
        ids
    }
    fn embed(&self, text: &str) -> Result<Option<Vec<f32>>> {
        let mut sum = vec![0f32; self.dims];
        let mut row = vec![0; self.dims];
        let base = 8 + 4 * self.scales.len();
        let ids = self.tokenize(text);
        let mut file = self.weights.lock().unwrap();
        for id in ids {
            let i = id as usize;
            file.seek(SeekFrom::Start((base + i * self.dims) as u64))?;
            file.read_exact(&mut row)?;
            for (s, &x) in sum.iter_mut().zip(&row) {
                *s += x as i8 as f32 * self.scales[i];
            }
        }
        drop(file);
        let norm = sum.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm < 1e-9 {
            return Ok(None);
        }
        for s in &mut sum {
            *s /= norm;
        }
        Ok(Some(sum))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positioned_reads_match_dense_vectors() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let vocab = ["read", "##er", "_", "##s", "a", "b", "1", "foo", "#", "##"];
        let mut bytes = Vec::new();
        bytes.extend((vocab.len() as u32).to_le_bytes());
        bytes.extend(256u32.to_le_bytes());
        for i in 0..vocab.len() {
            bytes.extend(((i + 1) as f32 / 19.0).to_le_bytes());
        }
        bytes.extend((0..vocab.len() * 256).map(|i| (i * 19 + i / 7) as u8));
        std::fs::write(dir.join("model.q8"), bytes).unwrap();
        std::fs::write(dir.join("vocab.txt"), vocab.join("\n")).unwrap();
        let rows = Reader::open(dir).unwrap();
        let full = embed::Model::load_dir(dir).unwrap();
        for q in ["read Readers readerz, foo!", "b_a#1", "FOO\x0b\r\nread\0er", "", &"#".repeat(1400)] {
            assert_eq!(rows.tokenize(q), full.tokenize(q));
            assert_eq!(rows.embed(q).unwrap(), full.embed(q));
        }
    }
}
