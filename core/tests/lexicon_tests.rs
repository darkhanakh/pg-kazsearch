//! The packed dictionary must answer like a set of words.

use std::collections::BTreeSet;
use std::fs;

use kazsearch_core::lexicon::Lexicon;

const LEXICON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/tsearch_data/kaz_stems.dict");
const BENCH_TOKENS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/bench_tokens.txt");

fn words(path: &str) -> BTreeSet<String> {
    fs::read_to_string(path).expect(path).lines().map(str::to_string).collect()
}

#[test]
fn the_shipped_dictionary_holds_exactly_its_words() {
    let lexicon = Lexicon::load(LEXICON).expect("kaz_stems.dict");
    let entries = words(LEXICON);
    let verbs = words(&format!("{LEXICON}.verbs"));
    assert_eq!(lexicon.len(), entries.len());
    assert!(lexicon.has_verb_set());
    for word in entries.iter().chain(&verbs).chain(&words(BENCH_TOKENS)) {
        assert_eq!(lexicon.contains(word), entries.contains(word), "{word}");
        assert_eq!(lexicon.is_verb_root(word), verbs.contains(word), "{word}");
        // Near misses: a cut word, a longer one, and its stored neighbours.
        for near in [format!("{word}а"), word.chars().skip(1).collect(), word.chars().take(3).collect()] {
            assert_eq!(lexicon.contains(&near), entries.contains(&near), "{near}");
        }
    }
}

#[test]
fn dictionary_files_may_have_comments_spaces_and_repeats() {
    let lexicon = Lexicon::from_text("# a comment\r\nалма\r\n\n  қала \nалма\nжаз", "жаз\nкел\n").unwrap();
    assert_eq!(lexicon.len(), 3);
    assert!(lexicon.contains("алма") && lexicon.contains("қала") && lexicon.contains("жаз"));
    assert!(!lexicon.contains("") && !lexicon.contains("# a comment") && !lexicon.contains("алма\r"));
    assert!(lexicon.is_verb_root("жаз") && !lexicon.is_verb_root("алма"));
    // A word that only the verbs file has is a verb and no dictionary entry.
    assert!(lexicon.is_verb_root("кел") && !lexicon.contains("кел"));
}

#[test]
fn a_word_that_is_too_long_is_an_error() {
    let long = "а".repeat(64);
    assert!(Lexicon::from_text(&long, "").unwrap_err().contains("too long"));
    assert!(Lexicon::from_text("алма", &long).is_err());
    assert!(Lexicon::from_text(&"а".repeat(63), "").is_ok());
}

#[test]
fn a_lexicon_grows_one_word_at_a_time() {
    let mut lexicon = Lexicon::new();
    assert!(lexicon.is_empty() && !lexicon.contains("алма"));
    let entries: Vec<String> = words(LEXICON).into_iter().take(5000).collect();
    for (i, word) in entries.iter().enumerate() {
        assert!(!lexicon.contains(word), "{word} before");
        lexicon.insert(word.clone());
        lexicon.insert(word.clone());
        assert_eq!(lexicon.len(), i + 1);
    }
    assert!(entries.iter().all(|word| lexicon.contains(word)));
    // Without verbs every entry counts as a verb root.
    assert!(!lexicon.has_verb_set() && lexicon.is_verb_root(&entries[0]));
    lexicon.insert_verb(entries[1].clone());
    assert!(lexicon.is_verb_root(&entries[1]) && !lexicon.is_verb_root(&entries[0]));
    assert_eq!(lexicon.len(), entries.len());
}
