//! The hash of the word tables. Not for untrusted keys in an unbounded table.

pub(crate) fn hash(bytes: &[u8]) -> u64 {
    let mut h = bytes.len() as u64;
    for chunk in bytes.chunks(8) {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        h = mix(h ^ u64::from_le_bytes(word));
    }
    mix(mix(h))
}

/// A product carries only upwards, so the last letters of an 8-byte chunk reach only
/// the top bits. The shift brings them down again. No two inputs give one output.
fn mix(h: u64) -> u64 {
    let h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^ (h >> 32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Words that differ only in their last letters, for every position of the end
    /// in a chunk, must spread over both ends of the hash.
    #[test]
    fn the_last_letters_reach_every_bit() {
        for prefix in 0..16 {
            let words: Vec<Vec<u8>> = (0..1u32 << 12)
                .map(|i| [vec![b'x'; prefix], vec![b'0' + (i & 63) as u8, b'0' + (i >> 6) as u8]].concat())
                .collect();
            let low: HashSet<u64> = words.iter().map(|w| hash(w) & 0xfff).collect();
            let high: HashSet<u64> = words.iter().map(|w| hash(w) >> 52).collect();
            let middle: HashSet<u64> = words.iter().map(|w| hash(w) >> 32 & 0xfff).collect();
            // 4,096 random draws from 4,096 values hit about 63% of them.
            for (name, part) in [("low", low), ("middle", middle), ("high", high)] {
                assert!(part.len() > 2300, "{name} bits, prefix of {prefix}: {} values", part.len());
            }
        }
    }
}
