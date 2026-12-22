/// Compare the rendered character count (including omission note) without
/// wrapping the sum or rounding the two parts independently.
pub(crate) fn fits(chars: usize, note: usize, tokens: usize) -> bool {
    (chars as u128 + note as u128).div_ceil(4) <= tokens as u128
}
