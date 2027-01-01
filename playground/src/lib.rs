//! The stemmer for a web page, without generated bindings.
//!
//! JavaScript writes UTF-8 into the buffer that [`input`] returns, calls
//! [`load`], [`stem`] or [`analyze`] with its length, and reads the answer from
//! [`output`]. WebAssembly here has one thread, so one state is enough.

mod parts;

use std::cell::RefCell;

use kazsearch_core::kbfold;
use kazsearch_core::lexicon::Lexicon;
use kazsearch_core::script::lower_kazakh;
use kazsearch_core::{KeyboardMode, StemConfig};

#[derive(Default)]
struct State {
    input: Vec<u8>,
    output: String,
    config: StemConfig,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Make room for `len` bytes of input and return their address.
#[no_mangle]
pub extern "C" fn input(len: usize) -> *mut u8 {
    STATE.with_borrow_mut(|state| {
        state.input.resize(len, 0);
        state.input.as_mut_ptr()
    })
}

/// Address of the last answer.
#[no_mangle]
pub extern "C" fn output() -> *const u8 {
    STATE.with_borrow(|state| state.output.as_ptr())
}

fn answer(f: impl FnOnce(&str, &StemConfig) -> String) -> usize {
    STATE.with_borrow_mut(|state| {
        let text = String::from_utf8_lossy(&state.input);
        state.output = f(&text, &state.config);
        state.output.len()
    })
}

/// The input is the dictionary, and after `dictionary_len` bytes its verbs.
/// Returns the number of words.
#[no_mangle]
pub extern "C" fn load(dictionary_len: usize) -> usize {
    STATE.with_borrow_mut(|state| {
        let (dictionary, verbs) = state.input.split_at(dictionary_len);
        let mut lexicon = Lexicon::new();
        for word in String::from_utf8_lossy(dictionary).lines() {
            lexicon.insert(word.to_string());
        }
        for word in String::from_utf8_lossy(verbs).lines() {
            lexicon.insert_verb(word.to_string());
        }
        let words = lexicon.len();
        state.config = StemConfig { lexicon: Some(lexicon), keyboard: KeyboardMode::Restore, ..StemConfig::default() };
        state.input = Vec::new();
        words
    })
}

/// The input is a list of words, one per line. So is the answer.
#[no_mangle]
pub extern "C" fn stem() -> usize {
    answer(|words, config| {
        let stems: Vec<String> = words.lines().map(|word| kazsearch_core::stem(word, config)).collect();
        stems.join("\n")
    })
}

/// The input is one word. The first line of the answer is its stem, the second
/// its spelling with restored Kazakh letters. The others are its parts, each with
/// a tab and its kind, and there are none when the word does not split.
#[no_mangle]
pub extern "C" fn analyze() -> usize {
    answer(analysis)
}

pub fn analysis(word: &str, config: &StemConfig) -> String {
    let stem = kazsearch_core::stem(word, config);
    let lowered = lower_kazakh(word);
    let lexicon = config.lexicon.as_ref();
    let restored = lexicon.and_then(|lexicon| {
        let trace = kbfold::explain(&lowered, config, lexicon);
        let accepted = trace.attempts.into_iter().find(|a| a.accepted && a.source != kbfold::Source::Stem);
        accepted.map(|a| a.candidate)
    });
    let spelling = restored.unwrap_or(lowered);
    let is_verb = lexicon.is_some_and(|lexicon| lexicon.is_verb_root(&stem));
    let mut lines = vec![stem.clone(), spelling.clone()];
    for (text, kind) in parts::split(&spelling, &stem, is_verb).unwrap_or_default() {
        lines.push(format!("{text}\t{kind}"));
    }
    lines.join("\n")
}
