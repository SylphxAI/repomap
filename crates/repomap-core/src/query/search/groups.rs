//! Keep fused chunks in a single allocation rather than a separate growable
//! vector per file. Links are indices so adding a late file can grow the buffer.
use super::{Cand, HashMap};

pub(super) struct Groups<'a> {
    heads: HashMap<u32, usize>,
    rows: Vec<(Cand<'a>, Option<usize>)>,
}

impl<'a> Groups<'a> {
    pub(super) fn new(chunks: usize, files: usize) -> Self {
        // Up to 30 whole-file BM25 hits may join after fusion.
        Self { heads: HashMap::with_capacity(chunks.min(files)), rows: Vec::with_capacity(chunks + 30) }
    }

    pub(super) fn contains(&self, file: u32) -> bool {
        self.heads.contains_key(&file)
    }

    pub(super) fn push(&mut self, file: u32, cand: Cand<'a>) {
        let previous = self.heads.insert(file, self.rows.len());
        self.rows.push((cand, previous));
    }

    pub(super) fn visit(&self, mut f: impl FnMut(u32, &mut Vec<Cand<'a>>)) {
        let mut scratch = Vec::new();
        for (&file, &head) in &self.heads {
            scratch.clear();
            let mut cursor = Some(head);
            while let Some(i) = cursor {
                let (cand, previous) = self.rows[i];
                scratch.push(cand);
                cursor = previous;
            }
            // Restore insertion order, including for the optional f32 reduction.
            scratch.reverse();
            f(file, &mut scratch);
        }
    }

    pub(super) fn sums(&self) -> HashMap<u32, f32> {
        let mut sums = HashMap::with_capacity(self.heads.len());
        self.visit(|file, cs| {
            sums.insert(file, cs.iter().map(|c| c.score).sum());
        });
        sums
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_buffer_matches_independent_file_vectors() {
        let labels = ["red".to_owned(), "blue".to_owned()];
        let words = [&labels[0], &labels[1]];
        for (n, files) in [(0, 1), (64, 64), (201, 53), (511, 1), (600, 7)] {
            let mut groups = Groups::new(n, files);
            let mut original = HashMap::<u32, Vec<Cand>>::new();
            // Interleaved keys, ties across both cutoffs, and a late join.
            for i in 0..=n {
                let file = if i == n { u32::MAX } else { (i % files) as u32 };
                let start = (n - i) as u32;
                let score = [1., 0.1, 0.1, 0.15, 0.2, 0.01][i % 6];
                let c = Cand { start, end: start + 2, sym: Some(i as u32), score, matched: &words[..i % 3] };
                assert_eq!(groups.contains(file), original.contains_key(&file));
                groups.push(file, c);
                original.entry(file).or_default().push(c);
            }
            let sums = groups.sums();
            groups.visit(|file, cs| {
                let mut expected = original.remove(&file).unwrap();
                let sum: f32 = expected.iter().map(|c| c.score).sum();
                assert_eq!(sums[&file].to_bits(), sum.to_bits());
                let check = |got: &[Cand], want: &[Cand]| {
                    assert_eq!(got.len(), want.len());
                    for (g, w) in got.iter().zip(want) {
                        assert_eq!(
                            (g.start, g.end, g.sym, g.score.to_bits(), g.matched),
                            (w.start, w.end, w.sym, w.score.to_bits(), w.matched)
                        );
                    }
                };
                check(cs, &expected);
                let cmp = |a: &Cand, b: &Cand| b.score.total_cmp(&a.score).then(a.start.cmp(&b.start));
                expected.sort_by(cmp);
                expected.truncate(9);
                super::super::top(cs, 9, cmp);
                check(cs, &expected);
            });
            assert!(original.is_empty());
        }
    }
}
