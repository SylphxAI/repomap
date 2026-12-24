//! Mounted indexes already contain document vectors. Keep the vocabulary
//! and row scales, read only the query weights, and fall back to the original
//! model for Unicode normalization and for indexing dirty source. Live
//! indexing uses Compact instead, which never loads that model.
use super::{embed, Mutex, OnceLock, Vec8, SPEC};
use anyhow::{ensure, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const DIMS: usize = 256;
const MAX_WORD_CHARS: usize = 100;

/// File-backed Potion reader with no fallback to the full model.
pub struct Compact(Reader);

impl Compact {
    pub(super) fn open(dir: &Path) -> Option<Self> {
        // Bound the weight working set to 256 KiB plus tags. Code files
        // typically share punctuation, keywords and identifier fragments.
        Reader::open(dir, 1024).ok().map(Self)
    }

    /// A 256-dimensional unit vector, or None for unknown text or read errors.
    /// Both files and queries use the same Unicode-aware tokenizer, bounded
    /// to 512 WordPieces from the first 512 × median piece length characters.
    /// It lowercases, separates ideographs and folds common Latin accents
    /// without requiring full Unicode decomposition.
    pub fn embed(&self, text: &str) -> Option<Vec<f32>> {
        self.0.embed(text).ok().flatten()
    }
}

pub struct Model {
    normal: OnceLock<Option<embed::Model>>,
    query: Option<Reader>,
}

impl Model {
    pub(super) fn load() -> Result<Self> {
        if std::env::var_os("REPOMAP_BASE").is_some() {
            if let Ok(query) = Reader::open(&embed::models_dir().join(SPEC.id), 0) {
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

struct Weights {
    file: File,
    cache: Vec<(u32, [u8; DIMS])>,
}

struct Reader {
    weights: Mutex<Weights>,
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
    fn open(dir: &Path, cached_rows: usize) -> Result<Self> {
        let mut file = File::open(dir.join("model.q8"))?;
        let mut head = [0; 8];
        file.read_exact(&mut head)?;
        let rows = u32::from_le_bytes(head[..4].try_into()?) as usize;
        let dims = u32::from_le_bytes(head[4..].try_into()?) as usize;
        ensure!(
            (1..=1_000_000).contains(&rows) && dims == DIMS && file.metadata()?.len() == 8 + rows as u64 * (4 + DIMS as u64),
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
        let weights = Mutex::new(Weights { file, cache: vec![(u32::MAX, [0; DIMS]); cached_rows] });
        Ok(Self { weights, scales, vocabulary, offsets, table, dims, cut: embed::MAX_TOKENS * median.max(1) })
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
    fn word(&self, word: &str, ids: &mut Vec<u32>) {
        if word.len() > MAX_WORD_CHARS && word.chars().count() > MAX_WORD_CHARS {
            return;
        }
        let prior = ids.len();
        let mut start = 0;
        while start < word.len() {
            let Some((end, id)) = (start + 1..=word.len())
                .rev()
                .filter(|&end| word.is_char_boundary(end))
                .find_map(|end| self.lookup(&word.as_bytes()[start..end], start > 0).map(|id| (end, id)))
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
        let mut word = String::new();
        for c in text.chars().take(self.cut) {
            if c.is_whitespace() {
                self.word(&word, &mut ids);
                word.clear();
            } else if c.is_control() || c == '\u{fffd}' || is_mark(c) {
                continue;
            } else if !c.is_alphanumeric() || is_ideograph(c) {
                self.word(&word, &mut ids);
                word.clear();
                self.word(c.encode_utf8(&mut [0; 4]), &mut ids);
            } else if word.len() <= 4 * MAX_WORD_CHARS {
                // Beyond this byte count the word is too long even if every
                // scalar uses four bytes. Drop the whole word at the boundary.
                if c.is_ascii() {
                    word.push(c.to_ascii_lowercase());
                } else {
                    word.extend(c.to_lowercase().filter(|&c| !is_mark(c)).map(fold_accent));
                }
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
        let ids = self.tokenize(text);
        if ids.is_empty() {
            return Ok(None);
        }
        let mut sum = vec![0f32; self.dims];
        let base = 8 + 4 * self.scales.len();
        let mut weights = self.weights.lock().unwrap();
        let Weights { file, cache } = &mut *weights;
        let mut scratch = (u32::MAX, [0; DIMS]);
        let slots = cache.len();
        for id in ids {
            let i = id as usize;
            let (tag, row) = if slots == 0 { &mut scratch } else { &mut cache[i % slots] };
            if *tag != id {
                // A failed read must not leave a partial row under its old ID.
                *tag = u32::MAX;
                file.seek(SeekFrom::Start((base + i * self.dims) as u64))?;
                file.read_exact(row)?;
                *tag = id;
            }
            for (s, &x) in sum.iter_mut().zip(row.iter()) {
                *s += x as i8 as f32 * self.scales[i];
            }
        }
        drop(weights);
        let norm = sum.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !norm.is_finite() || norm < 1e-9 {
            return Ok(None);
        }
        for s in &mut sum {
            *s /= norm;
        }
        Ok(Some(sum))
    }
}

fn is_ideograph(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2fa1f | 0x30000..=0x323af)
}

fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0xfe20..=0xfe2f)
}

// The compact path folds common Latin accents, not full Unicode NFD.
fn fold_accent(c: char) -> char {
    match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let vocab = ["read", "##er", "_", "##s", "a", "b", "1", "foo", "#", "##", "cafe", "中", "文", "да", "λ", "##λ"];
        let mut bytes = Vec::new();
        bytes.extend((vocab.len() as u32).to_le_bytes());
        bytes.extend(256u32.to_le_bytes());
        for i in 0..vocab.len() {
            bytes.extend(((i + 1) as f32 / 19.0).to_le_bytes());
        }
        bytes.extend((0..vocab.len() * 256).map(|i| (i * 19 + i / 7) as u8));
        std::fs::write(dir.join("model.q8"), bytes).unwrap();
        std::fs::write(dir.join("vocab.txt"), vocab.join("\n")).unwrap();
        t
    }

    #[test]
    fn positioned_reads_match_dense_vectors() {
        let t = fixture();
        let dir = t.path();
        let rows = Reader::open(dir, 0).unwrap();
        let compact = Compact::open(dir).unwrap();
        let full = embed::Model::load_dir(dir).unwrap();
        for q in ["read Readers readerz, foo!", "b_a#1", "FOO\x0b\r\nread\0er", "", &"#".repeat(1400)] {
            assert_eq!(rows.tokenize(q), full.tokenize(q));
            assert_eq!(rows.embed(q).unwrap(), full.embed(q));
            assert_eq!(compact.embed(q), full.embed(q));
        }
    }

    #[test]
    fn compact_handles_unicode_and_bounds_input_by_characters() {
        let t = fixture();
        let compact = Compact::open(t.path()).unwrap();
        let v = compact.embed("Café中文　ДА").unwrap();
        assert_eq!(v.len(), DIMS);
        assert!((v.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-5);
        assert_eq!(compact.embed("cafe\u{301} 中 文 да"), Some(v));
        assert_eq!(compact.0.tokenize("Café中文　ДА"), [10, 11, 12, 13]);
        assert_eq!(compact.0.tokenize(&"Λ".repeat(100)).len(), 100);
        assert!(compact.embed(&"Λ".repeat(101)).is_none());
        assert_eq!(compact.0.tokenize(&"中".repeat(1000)).len(), embed::MAX_TOKENS);
        let prefix = "　".repeat(compact.0.cut - 1);
        assert_eq!(compact.embed(&format!("{prefix}中文")), compact.embed("中"));
    }

    #[test]
    fn compact_does_not_load_weights_eagerly_or_fall_back_on_read_error() {
        let t = fixture();
        let compact = Compact::open(t.path()).unwrap();
        let cached = compact.embed("read").unwrap();
        std::fs::write(t.path().join("model.q8"), []).unwrap();
        assert!(compact.embed("foo").is_none());
        assert_eq!(compact.embed("read"), Some(cached));
        assert!(Compact::open(t.path()).is_none());
    }
}
