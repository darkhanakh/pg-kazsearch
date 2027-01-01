//! `StemCache` must never change a stem.

use std::fs;

use kazsearch_core::cache::StemCache;
use kazsearch_core::lexicon::Lexicon;
use kazsearch_core::{stem, KeyboardMode, StemConfig};

const LEXICON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/tsearch_data/kaz_stems.dict");
const BENCH_TOKENS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/bench_tokens.txt");

#[test]
fn cached_stems_equal_computed_stems() {
    let tokens = fs::read_to_string(BENCH_TOKENS).expect("bench_tokens.txt");
    for keyboard in [KeyboardMode::Exact, KeyboardMode::Restore] {
        let cfg = StemConfig {
            lexicon: Some(Lexicon::load(LEXICON).expect("kaz_stems.dict")),
            keyboard,
            ..StemConfig::default()
        };
        let mut cache = StemCache::new();
        // 45,708 words in 16,384 slots evict each other all the time. Asking for
        // each word again at once, and for an older word, reads both slots.
        let words: Vec<&str> = tokens.lines().collect();
        for (i, word) in words.iter().enumerate() {
            let want = stem(word, &cfg);
            assert_eq!(cache.stem(word, &cfg), want, "{word}");
            assert_eq!(cache.stem(word, &cfg), want, "{word}, second time");
            let older = words[i.saturating_sub(97)];
            assert_eq!(cache.stem(older, &cfg), stem(older, &cfg), "{older}, later");
        }
    }
}

#[test]
fn unusual_words_pass_through_the_cache() {
    let cfg = StemConfig::default();
    let mut cache = StemCache::new();
    let long = "мектеп".repeat(40);
    for word in ["", "а", "Алмалар", "алмалар", "almalar", "🙂", "a\0b", "жекпе-жекте", long.as_str()] {
        for _ in 0..3 {
            assert_eq!(cache.stem(word, &cfg), stem(word, &cfg), "{word:?}");
        }
    }
}
