//! The dictionary, packed for a process that is one of many.
//!
//! PostgreSQL gives every connection its own copy, so the size and the load time
//! matter as much as the lookup. All words sit in one string, and the tables
//! hold positions in it. The whole Kazakh dictionary is four allocations.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::OnceLock;

use crate::hash::hash;
use crate::kbfold::FoldIndex;
use crate::MAX_STEM_BYTES;

/// Open-addressing hash table of `u32` values. It stores no keys: the caller
/// compares the values that [`Table::find`] returns for a hash.
#[derive(Clone, Debug, Default)]
pub(crate) struct Table {
    /// One byte per slot, 0 when it is empty and seven bits of the hash when not.
    /// A lookup that fails, which is the usual case, reads only these.
    tags: Vec<u8>,
    values: Vec<u32>,
    used: usize,
}

impl Table {
    pub(crate) fn with_capacity(n: usize) -> Self {
        let slots = (n * 4 / 3 + 1).next_power_of_two();
        Self { tags: vec![0; slots], values: vec![0; slots], used: 0 }
    }

    fn is_full(&self) -> bool {
        (self.used + 1) * 4 > self.tags.len() * 3
    }

    fn tag(hash: u64) -> u8 {
        hash as u8 | 0x80
    }

    fn start(&self, hash: u64) -> usize {
        (hash >> 32) as usize & self.tags.len().wrapping_sub(1)
    }

    /// Slots to visit for `hash`. Ends at an empty one, which a table that is
    /// never full always has.
    fn probe(&self, hash: u64) -> impl Iterator<Item = usize> + '_ {
        let mask = self.tags.len().wrapping_sub(1);
        let start = self.start(hash);
        (0..self.tags.len()).map(move |i| (start + i) & mask).take_while(|&slot| self.tags[slot] != 0)
    }

    /// Values that were inserted with `hash`, and a few others.
    pub(crate) fn find(&self, hash: u64) -> impl Iterator<Item = u32> + '_ {
        self.probe(hash).filter(move |&slot| self.tags[slot] == Self::tag(hash)).map(|slot| self.values[slot])
    }

    pub(crate) fn insert(&mut self, hash: u64, value: u32) {
        debug_assert!(!self.is_full());
        let slot = (self.start(hash) + self.probe(hash).count()) & (self.tags.len() - 1);
        self.tags[slot] = Self::tag(hash);
        self.values[slot] = value;
        self.used += 1;
    }
}

/// A table value is the position of a word in [`Lexicon::text`] and two flags.
const ENTRY: u32 = 1;
const VERB: u32 = 2;
const FLAG_BITS: u32 = 2;
/// The flags leave 30 bits for a position.
const MAX_TEXT_BYTES: usize = 1 << (u32::BITS - FLAG_BITS);

#[derive(Clone, Debug, Default)]
pub struct Lexicon {
    /// Every word, each after one byte with its length.
    text: String,
    /// Words of the dictionary (`ENTRY`) and verb lemmas from the optional
    /// `<dict>.verbs` sibling file (`VERB`). The verbs gate verb-root reductions
    /// (-у/-ю, -ған participles, -п converbs) so they never land on noun
    /// homographs.
    words: Table,
    entries: usize,
    verbs: usize,
    /// Keyboard-fold index, derived from the entries on first use and dropped
    /// by `insert`/`insert_verb`, so it can never disagree with the entry
    /// set. `OnceLock` keeps `Lexicon: Sync` for the Elasticsearch
    /// `Arc<StemConfig>` shared across analysis threads.
    fold: OnceLock<FoldIndex>,
}

/// Proof that a string is a lexicon entry. Only [`Lexicon::verify`] builds
/// one, so keyboard restoration cannot return a stem that was not checked
/// against the dictionary, which is the invariant its idempotence argument
/// rests on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LexStem(String);

impl LexStem {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

/// Words of a dictionary file: one per line, `#` starts a comment line.
fn lines(content: &str) -> impl Iterator<Item = &str> {
    content.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'))
}

impl Lexicon {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let path = path.as_ref();
        let entries = fs::read_to_string(path)?;

        // Sibling-file convention: `kaz_stems.dict.verbs` next to the main
        // dict, produced by scripts/build_lexicon.py. Loaded automatically so
        // no consumer (pg_ext, ES plugin, CLI) needs a new config option.
        let mut verbs_name = path.file_name().unwrap_or_default().to_os_string();
        verbs_name.push(".verbs");
        let verbs_path = path.with_file_name(verbs_name);
        let verbs = if verbs_path.is_file() { fs::read_to_string(&verbs_path)? } else { String::new() };

        Self::from_text(&entries, &verbs).map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))
    }

    /// Build from the contents of a dictionary file and of its verbs file. Fails
    /// when a word has `MAX_STEM_BYTES` or more, or when the files are too large.
    pub fn from_text(entries: &str, verbs: &str) -> Result<Self, String> {
        // A word takes one byte for its length here and at least one for the line end there.
        if entries.len() + verbs.len() >= MAX_TEXT_BYTES {
            return Err("lexicon too large: the limit is 1 GiB".to_string());
        }
        let mut lexicon = Self {
            text: String::with_capacity(entries.len()),
            words: Table::with_capacity(entries.bytes().filter(|&b| b == b'\n').count() + 1),
            ..Self::default()
        };
        for (content, flag) in [(entries, ENTRY), (verbs, VERB)] {
            for word in lines(content) {
                if word.len() >= MAX_STEM_BYTES {
                    return Err(format!("lexicon entry too long: \"{word}\""));
                }
                lexicon.add(word, flag);
            }
        }
        Ok(lexicon)
    }

    fn word_at(&self, position: usize) -> &str {
        let start = position + 1;
        &self.text[start..start + self.text.as_bytes()[position] as usize]
    }

    /// The flags of `word`, 0 when it is unknown.
    fn flags(&self, word: &str) -> u32 {
        self.words
            .find(hash(word.as_bytes()))
            .find(|value| self.word_at((value >> FLAG_BITS) as usize) == word)
            .map_or(0, |value| value & (ENTRY | VERB))
    }

    fn add(&mut self, word: &str, flag: u32) {
        let old = self.flags(word);
        if word.len() >= MAX_STEM_BYTES || old & flag != 0 {
            return;
        }
        self.fold = OnceLock::new();
        if flag == ENTRY {
            self.entries += 1;
        } else {
            self.verbs += 1;
        }
        let h = hash(word.as_bytes());
        if old != 0 {
            let known = self.words.probe(h).find(|&slot| {
                self.words.tags[slot] == Table::tag(h)
                    && self.word_at((self.words.values[slot] >> FLAG_BITS) as usize) == word
            });
            if let Some(slot) = known {
                self.words.values[slot] |= flag;
            }
            return;
        }
        if self.words.is_full() {
            let mut larger = Table::with_capacity(self.words.used + 1);
            for (_, value) in self.words.tags.iter().zip(&self.words.values).filter(|(tag, _)| **tag != 0) {
                larger.insert(hash(self.word_at((value >> FLAG_BITS) as usize).as_bytes()), *value);
            }
            self.words = larger;
        }
        assert!(self.text.len() < MAX_TEXT_BYTES, "a lexicon holds at most 1 GiB of words");
        let position = self.text.len() as u32;
        // Shorter than MAX_STEM_BYTES, so the length is one ASCII byte.
        self.text.push(word.len() as u8 as char);
        self.text.push_str(word);
        self.words.insert(h, position << FLAG_BITS | flag);
    }

    pub fn contains(&self, word: &str) -> bool {
        self.flags(word) & ENTRY != 0
    }

    pub fn verify(&self, word: &str) -> Option<LexStem> {
        self.contains(word).then(|| LexStem(word.to_owned()))
    }

    /// Positions of the dictionary words.
    pub(crate) fn entry_positions(&self) -> impl Iterator<Item = u32> + '_ {
        let occupied = self.words.tags.iter().zip(&self.words.values).filter(|(tag, _)| **tag != 0);
        occupied.filter(|(_, value)| **value & ENTRY != 0).map(|(_, value)| value >> FLAG_BITS)
    }

    /// The word at a position from [`Lexicon::entry_positions`].
    pub(crate) fn entry(&self, position: u32) -> &str {
        self.word_at(position as usize)
    }

    pub(crate) fn fold_index(&self) -> &FoldIndex {
        self.fold.get_or_init(|| FoldIndex::build(self))
    }

    /// True when `word` is a known verb root. Falls back to plain dictionary
    /// membership when no verb set was loaded, preserving the pre-sibling
    /// behavior of verb-root reductions.
    pub fn is_verb_root(&self, word: &str) -> bool {
        self.flags(word) & if self.verbs == 0 { ENTRY } else { VERB } != 0
    }

    pub fn has_verb_set(&self) -> bool {
        self.verbs != 0
    }

    /// Words of `MAX_STEM_BYTES` or more are ignored, because the stemmer never
    /// looks them up.
    pub fn insert(&mut self, word: String) {
        self.add(&word, ENTRY);
    }

    /// Insert a verb lemma (also added to the general entry set, mirroring
    /// the builder, which writes verbs into both files).
    pub fn insert_verb(&mut self, word: String) {
        self.add(&word, ENTRY);
        self.add(&word, VERB);
    }

    pub fn len(&self) -> usize {
        self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn longest_probe(table: &Table, hashes: impl Iterator<Item = u64>) -> usize {
        hashes.map(|h| table.probe(h).count()).max().unwrap_or(0)
    }

    /// Words of 8 bytes with one beginning once piled up in 8 slots.
    #[test]
    fn words_that_differ_in_the_last_letters_spread_out() {
        for prefix in ["", "пр", "prefix", "prefixprefixpr"] {
            let words: Vec<String> = (0x24..0x7f_u8)
                .flat_map(|a| (0x24..0x7f_u8).map(move |b| format!("{prefix}{}{}", a as char, b as char)))
                .collect();
            let lexicon = Lexicon::from_text(&words.join("\n"), "").unwrap();
            assert_eq!(lexicon.len(), words.len());
            let longest = longest_probe(&lexicon.words, words.iter().map(|w| hash(w.as_bytes())));
            assert!(longest < 100, "{prefix}: {longest} slots");
        }
    }

    #[test]
    fn a_table_doubles_when_it_grows() {
        let mut lexicon = Lexicon::new();
        let mut slots = 0;
        for i in 0..5000 {
            lexicon.insert(format!("сөз{i}"));
            let now = lexicon.words.tags.len();
            assert!(now == slots || now == slots * 2 || slots == 0, "{slots} to {now}");
            slots = now;
        }
    }
}
