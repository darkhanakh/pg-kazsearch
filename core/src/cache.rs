//! A fixed-size cache of recent stems.
//!
//! Running text repeats its words, so most calls to [`crate::stem`] compute a
//! stem that was computed moments ago. `stem` stays a pure function of the word
//! and the configuration: the caller owns the cache, and must use one cache per
//! configuration.

use crate::hash::hash;
use crate::{stem, StemConfig};

const SLOTS: usize = 1 << 14;
const SLOT_BYTES: usize = 64;

/// Length of the word, length of the stem, then both texts. The first byte is 0
/// in an empty slot. Words that do not fit are not cached.
type Slot = [u8; SLOT_BYTES];

fn stem_in<'a>(slot: &'a Slot, word: &[u8]) -> Option<&'a str> {
    let (n, m) = (slot[0] as usize, slot[1] as usize);
    if n == 0 || slot[2..2 + n] != *word {
        return None;
    }
    std::str::from_utf8(&slot[2 + n..2 + n + m]).ok()
}

fn slot_for(word: &[u8], stem: &[u8]) -> Option<Slot> {
    let (n, m) = (word.len(), stem.len());
    if n == 0 || 2 + n + m > SLOT_BYTES {
        return None;
    }
    let mut slot = [0; SLOT_BYTES];
    slot[0] = n as u8;
    slot[1] = m as u8;
    slot[2..2 + n].copy_from_slice(word);
    slot[2 + n..2 + n + m].copy_from_slice(stem);
    Some(slot)
}

pub struct StemCache {
    /// `SLOTS` slots. One flat buffer of zeros, because `vec!` then asks the
    /// allocator for zeroed memory and the system provides its pages on first
    /// use. A connection that stems a few queries does not pay for the table.
    bytes: Vec<u8>,
}

impl Default for StemCache {
    fn default() -> Self {
        Self::new()
    }
}

impl StemCache {
    /// Takes at most 1 MB.
    pub fn new() -> Self {
        Self { bytes: vec![0; SLOTS * SLOT_BYTES] }
    }

    /// Same result as `stem(word, cfg)`. Every call on one cache must pass the
    /// same configuration.
    pub fn stem(&mut self, word: &str, cfg: &StemConfig) -> String {
        let key = word.as_bytes();
        let (slots, _) = self.bytes.as_chunks_mut::<SLOT_BYTES>();
        // A word has two possible slots. The first holds the newer of the two.
        let first = slot_index(key);
        let second = first + 1;
        if let Some(hit) = stem_in(&slots[first], key) {
            return hit.to_string();
        }
        if let Some(hit) = stem_in(&slots[second], key) {
            let hit = hit.to_string();
            slots.swap(first, second);
            return hit;
        }
        let result = stem(word, cfg);
        if let Some(slot) = slot_for(key, result.as_bytes()) {
            slots[second] = slots[first];
            slots[first] = slot;
        }
        result
    }
}

/// The first slot of the pair that belongs to a word. It is always the even one, so
/// that all words of a pair agree on which slot is newer.
fn slot_index(key: &[u8]) -> usize {
    (hash(key) >> (64 - SLOTS.trailing_zeros())) as usize & !1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(cache: &StemCache, word: &str) -> bool {
        let (slots, _) = cache.bytes.as_chunks::<SLOT_BYTES>();
        slots.iter().any(|slot| stem_in(slot, word.as_bytes()).is_some())
    }

    /// Two words that share a pair of slots must both stay, in any order.
    #[test]
    fn two_words_fit_in_one_pair_of_slots() {
        let cfg = StemConfig::default();
        let words: Vec<String> = (0..40_000).map(|i| format!("сөз{i}")).collect();
        let mut pairs: Vec<Vec<&String>> = vec![Vec::new(); SLOTS / 2];
        words.iter().for_each(|word| pairs[slot_index(word.as_bytes()) / 2].push(word));
        for pair in pairs.iter().filter(|pair| pair.len() >= 2) {
            let mut cache = StemCache::new();
            cache.stem(pair[0], &cfg);
            cache.stem(pair[1], &cfg);
            assert!(holds(&cache, pair[0]) && holds(&cache, pair[1]), "{} {}", pair[0], pair[1]);
        }
    }
}
