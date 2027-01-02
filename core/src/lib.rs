pub mod text;
pub mod rules;
pub mod lexicon;
pub mod explore;
pub mod script;
pub mod kbfold;
pub mod cache;
mod hash;

use explore::ExploreResult;
use kbfold::Input;
use rules::{is_nominal_suffix_chain, LAYER_VPERSON, LAYER_VVOICE, NOUN_LAYERS, VERB_LAYERS, POSS_VOWEL_SUFFIXES};
use script::{LatinAnalysis, ScriptClass};
use explore::concat_on_stack;
use text::{count_syllables, fill_prefix_tables, utf8_char_count, utf8_last_cp, is_vowel, PrefixTables};
use lexicon::Lexicon;

pub const MAX_STEM_BYTES: usize = 128;

#[derive(Clone, Debug)]
pub struct PenaltyWeights {
    pub w_no_strip: f64,
    pub w_short_char: f64,
    pub w_no_syll: f64,
    pub w_two_char: f64,
    pub w_three_one: f64,
    pub w_deriv: f64,
    pub w_weak: f64,
    pub w_single_char: f64,
    pub w_verb_all_weak: f64,
    pub w_nik_deriv: f64,
    pub w_final_cons: f64,
    pub w_nominal_inf: f64,
    pub w_verbal_inf: f64,
    pub w_removed: f64,
    pub w_verb_track: f64,
}

impl Default for PenaltyWeights {
    fn default() -> Self {
        Self {
            w_no_strip: 6.0,
            w_short_char: 120.0,
            w_no_syll: 90.0,
            w_two_char: 8.0,
            w_three_one: 2.5,
            w_deriv: 3.2,
            w_weak: 2.5,
            w_single_char: 1.2,
            w_verb_all_weak: 10.0,
            w_nik_deriv: 20.0,
            w_final_cons: 4.0,
            w_nominal_inf: 3.9,
            w_verbal_inf: 4.2,
            w_removed: 0.32,
            w_verb_track: 1.2,
        }
    }
}

#[derive(Clone, Debug)]
pub struct StemConfig {
    pub derivation: bool,
    pub max_steps: i32,
    pub lexicon: Option<Lexicon>,
    pub weights: PenaltyWeights,
    pub script_mode: ScriptMode,
    pub keyboard: KeyboardMode,
}

impl Default for StemConfig {
    fn default() -> Self {
        Self {
            derivation: true,
            max_steps: 8,
            lexicon: None,
            weights: PenaltyWeights::default(),
            script_mode: ScriptMode::Auto,
            keyboard: KeyboardMode::Exact,
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ScriptMode {
    Auto,
    CyrillicOnly,
}

/// How `stem()` treats tokens that may have been typed on a Russian layout.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum KeyboardMode {
    /// Byte-for-byte today's behavior. The library default, so existing
    /// indexes, parity snapshots and embedders are unaffected.
    #[default]
    Exact,
    /// Restore Kazakh letters typed as their Russian-layout neighbours
    /// (қ→к ғ→г ң→н ұ/ү→у і→и ә→а ө→о һ→х) before stemming, when the
    /// lexicon proves the restored reading. Inert without a lexicon.
    Restore,
}

#[derive(Clone, Debug)]
pub(crate) struct StemOutcome {
    pub(crate) stem: String,
    best: explore::Candidate,
}

/// Re-segments a stem the BFS cut one vowel too early. Stripping -ын from
/// жылына leaves жыл, but the stem is жылы and its final vowel was taken as
/// the first letter of the suffix. Only that letter can be handed back, and
/// only when the result is a lexicon entry.
///
/// A lexeme that is already a lexicon entry is a complete lemma, so негіз-і-нде
/// and ел-ім-із stay put. Two verbal readings are overturned. The reflexive
/// -ын/-ін peeled off a non-verb (жыл-ын-ады) is really a vowel-final stem
/// with plain -н, so it becomes жылы. A verb root cut by a verbal suffix
/// (бер-іл-ді) stays unless the rest of the word is a noun inflection chain,
/// which marks the verbal parse as spurious (жел-іс-ін is желі-сі-н).
fn restore_lexicon_vowel(word: &str, lexeme: &str, lexicon: &Lexicon, best: &explore::Candidate) -> String {
    if best.steps < 2 || lexeme.is_empty() || lexeme.len() >= MAX_STEM_BYTES {
        return lexeme.to_string();
    }

    if utf8_last_cp(lexeme).map_or(true, |cp| is_vowel(cp)) {
        return lexeme.to_string();
    }

    let Some(suffix) = best.last_suffix else {
        return lexeme.to_string();
    };
    let Some(first) = suffix.chars().next().filter(|c| is_vowel(*c)) else {
        return restore_verb_stem_vowel(lexeme, lexicon);
    };

    let mut vowel = [0u8; 4];
    let mut buf = [0u8; MAX_STEM_BYTES];
    let Some(trial) = concat_on_stack(lexeme, first.encode_utf8(&mut vowel), &mut buf) else {
        return lexeme.to_string();
    };
    if !lexicon.contains(trial) {
        return restore_verb_stem_vowel(lexeme, lexicon);
    }

    if lexicon.contains(lexeme) {
        let verb_root = lexicon.has_verb_set() && lexicon.is_verb_root(lexeme);
        let reflexive = best.last_layer == LAYER_VVOICE && matches!(suffix, "ын" | "ін");
        let spurious_verbal =
            best.last_layer >= LAYER_VPERSON && is_nominal_suffix_chain(word.get(trial.len()..).unwrap_or(""));
        let restore = if verb_root { spurious_verbal } else { reflexive };
        if !restore {
            return lexeme.to_string();
        }
    }

    trial.to_string()
}

/// A consonant suffix cannot hand back a vowel, but a verb stem ending in the
/// -а/-е of a denominal or passive base (қорғала-, міндетте-) is still cut
/// before it. Only a verb root of the lexicon qualifies.
fn restore_verb_stem_vowel(lexeme: &str, lexicon: &Lexicon) -> String {
    if lexicon.contains(lexeme) || !lexicon.has_verb_set() {
        return lexeme.to_string();
    }
    let mut buf = [0u8; MAX_STEM_BYTES];
    let vowels: &[&str] = match text::strong_vowel_class(lexeme) {
        Some(true) => &["а"],
        Some(false) => &["е"],
        None => &["а", "е"],
    };
    for vowel in vowels {
        if let Some(trial) = concat_on_stack(lexeme, vowel, &mut buf) {
            if lexicon.is_verb_root(trial) {
                return trial.to_string();
            }
        }
    }
    lexeme.to_string()
}

// main function to stem a word, entrypoint for the library
pub fn stem(word: &str, cfg: &StemConfig) -> String {
    if word.is_empty() {
        return String::new();
    }

    let analyzed = script::analyze_input(word);

    if cfg.script_mode == ScriptMode::CyrillicOnly {
        return match analyzed.class {
            ScriptClass::Cyrillic => stem_word(&analyzed.lowered, Input::Cyrillic, cfg),
            _ => stem_separated_cyrillic(&analyzed.lowered, cfg).unwrap_or(analyzed.lowered),
        };
    }

    match analyzed.class {
        ScriptClass::Cyrillic => stem_word(&analyzed.lowered, Input::Cyrillic, cfg),
        ScriptClass::Latin => {
            let latin = match analyzed.latin.as_ref() {
                Some(v) => v,
                None => return analyzed.lowered,
            };
            stem_latin(latin, cfg).unwrap_or(analyzed.lowered)
        }
        ScriptClass::Mixed | ScriptClass::Unsupported => {
            stem_separated_cyrillic(&analyzed.lowered, cfg).unwrap_or(analyzed.lowered)
        }
    }
}

/// Collapse a stem onto the lexicon root it was derived from, so query and
/// document inflections of one lexeme meet at the same stem:
///
/// * `-у/-ю` verbal nouns: `өзгеру`→`өзгер`, `көбею`→`көбей`. The nominalized
///   infinitive is itself a dictionary entry, so the safety valve keeps it and
///   `өзгеруі`→`өзгеру` never met `өзгерді`→`өзгер`.
/// * denominal verbs `-да/-де/-та/-те/-ла/-ле`: `арзанда`→`арзан`, so
///   `арзандады` meets `арзандауы` (which the noun track derives to `арзан`).
/// * `-ған/-ген/-қан/-кен` participles: frequent participles are lexicalized
///   as Apertium dictionary entries (`тағайындалған`, `анықталған`), so the
///   safety valve kept them whole while the finite past (`тағайындалды`)
///   stemmed to the passive root `тағайындал` — 68 corpus articles carried
///   `тағайындалған` and none were indexed under the root.
/// * converb `-ып/-іп/-п` (verb set required): `асырап`→`асыра`. The bare
///   `-п` after a vowel has no BFS rule, so these passed through unstemmed.
///
/// The base must be a lexicon entry with >= 2 syllables: single-syllable roots
/// collide with unrelated homographs (`ату`→`ат` "horse", `аю`→`ай` "moon").
/// Glides (у/ю) are excluded from the syllable count — `сауда` "trade" must
/// not reduce to `сау` "healthy" just because `у` counts as a back vowel.
fn strong_syllables(s: &str) -> i32 {
    s.chars()
        .filter(|&c| (is_vowel(c) || text::is_loan_vowel(c)) && c != 'у' && c != 'ю')
        .count() as i32
}

fn reduce_to_lexicon_root(stem: &str, lex: &Lexicon) -> Option<String> {
    // -у/-ю verbal nouns and -ған participles attach to verb stems only, so
    // the reduction target must be a verb root (falls back to plain dict
    // membership when no .verbs sibling was loaded).
    if let Some(base) = stem.strip_suffix('у') {
        if strong_syllables(base) >= 2 && lex.is_verb_root(base) {
            return Some(base.to_string());
        }
        return None;
    }
    if let Some(base) = stem.strip_suffix('ю') {
        if strong_syllables(base) >= 2 {
            let root = format!("{base}й");
            if lex.is_verb_root(&root) {
                return Some(root);
            }
        }
        return None;
    }
    for sfx in ["ған", "ген", "қан", "кен"] {
        if let Some(base) = stem.strip_suffix(sfx) {
            // The syllable guard blocks participle-shaped nominal homographs
            // (қорған "fortress" → қор, туған "native" → ту).
            if strong_syllables(base) >= 2 && lex.is_verb_root(base) {
                return Some(base.to_string());
            }
            return None;
        }
    }
    // Converb -ып/-іп/-п: only with an explicit verb set — the general dict
    // is too loose here. Converbs never lexicalize, so a dictionary entry
    // ending this way is a noun (талап "demand", кітап "book") and is kept.
    // Suffixes are tried longest-first without early return: оқып parses as
    // оқ+ып (fails, 1 syllable) and then correctly as оқы+п.
    if lex.has_verb_set() && !lex.contains(stem) {
        for sfx in ["ып", "іп", "п"] {
            if let Some(base) = stem.strip_suffix(sfx) {
                if strong_syllables(base) >= 2 && lex.is_verb_root(base) {
                    return Some(base.to_string());
                }
            }
        }
    }
    for sfx in ["да", "де", "та", "те", "ла", "ле"] {
        if let Some(base) = stem.strip_suffix(sfx) {
            if strong_syllables(base) >= 2 && lex.contains(base) {
                return Some(base.to_string());
            }
            return None;
        }
    }
    None
}

/// The single entry point for a whole lowercased Cyrillic token. `stem()`
/// and the last run of a hyphenated token both come through here, so
/// keyboard restoration applies to both identically. `Restore` without a
/// lexicon has no evidence source and degrades to `Exact`.
fn stem_word(txt: &str, input: Input, cfg: &StemConfig) -> String {
    match (cfg.keyboard, cfg.lexicon.as_ref()) {
        (KeyboardMode::Restore, Some(lex)) => kbfold::resolve(txt, input, cfg, lex),
        _ => stem_cyrillic(txt, cfg).stem,
    }
}

/// Fixed-point driver for Cyrillic stemming. A single BFS pass is not
/// idempotent: `stem(таратқандар)` = `таратқан` while `stem(таратқан)` =
/// `тарат`, so the plural form and the bare participle never met in the
/// index. Re-running the winner through selection (plus
/// [`reduce_to_lexicon_root`]) until it stabilizes makes `stem(stem(w)) ==
/// stem(w)` hold by construction. Only enabled with a lexicon: the lexicon
/// safety valve is what keeps repeated passes from compounding overstemming.
pub(crate) fn stem_cyrillic(txt: &str, cfg: &StemConfig) -> StemOutcome {
    let first = stem_canonical(txt, cfg);
    let lex = match cfg.lexicon {
        Some(ref l) => l,
        None => return first,
    };

    let mut cur = match reduce_to_lexicon_root(&first.stem, lex) {
        Some(r) => r,
        None => first.stem.clone(),
    };

    // Nothing was stripped, so the next pass would repeat the first one.
    if cur == txt {
        return StemOutcome { stem: cur, best: first.best };
    }

    let mut seen: Vec<String> = Vec::with_capacity(4);
    for _ in 0..4 {
        if cur.is_empty() {
            break;
        }
        let mut next = stem_canonical(&cur, cfg).stem;
        if let Some(r) = reduce_to_lexicon_root(&next, lex) {
            next = r;
        }
        if next == cur {
            break;
        }
        if seen.contains(&next) {
            // Oscillation (stem <-> repaired form). Pick a deterministic
            // representative so both cycle members map to the same stem.
            if (next.len(), next.as_str()) < (cur.len(), cur.as_str()) {
                cur = next;
            }
            break;
        }
        seen.push(std::mem::replace(&mut cur, next));
    }

    StemOutcome { stem: cur, best: first.best }
}

/// Hyphenated/apostrophe Cyrillic tokens (жекпе-жекте, көші-қонның) are
/// classified Unsupported by `classify_script`, so they used to pass through
/// unstemmed. Kazakh inflects the final element of such compounds: stem the
/// last Cyrillic run in place and keep the rest of the token verbatim.
fn stem_separated_cyrillic(lowered: &str, cfg: &StemConfig) -> Option<String> {
    let mut has_sep = false;
    for ch in lowered.chars() {
        if matches!(ch, '-' | '\'' | '\u{2019}' | '\u{02BC}') {
            has_sep = true;
        } else if !script::is_cyrillic_letter(ch) {
            return None;
        }
    }
    if !has_sep {
        return None;
    }

    let mut last_run: Option<(usize, usize)> = None;
    let mut cur_start: Option<usize> = None;
    for (i, ch) in lowered.char_indices() {
        if script::is_cyrillic_letter(ch) {
            let s = *cur_start.get_or_insert(i);
            last_run = Some((s, i + ch.len_utf8()));
        } else {
            cur_start = None;
        }
    }
    let (start, end) = last_run?;

    let stemmed = stem_word(&lowered[start..end], Input::Cyrillic, cfg);
    let mut out = String::with_capacity(start + stemmed.len() + (lowered.len() - end));
    out.push_str(&lowered[..start]);
    out.push_str(&stemmed);
    out.push_str(&lowered[end..]);
    Some(out)
}

fn no_strip_candidate(len: usize) -> explore::Candidate {
    explore::Candidate {
        len: len as i32,
        ..Default::default()
    }
}

fn stem_canonical(txt: &str, cfg: &StemConfig) -> StemOutcome {
    let len = txt.len();

    // Adversarially long tokens: skip exploration entirely, mirroring the
    // lexicon loader's MAX_STEM_BYTES bound.
    if len >= MAX_STEM_BYTES {
        return StemOutcome {
            stem: txt.to_string(),
            best: no_strip_candidate(len),
        };
    }

    let prefix = fill_prefix_tables(&txt);

    if prefix.syll[len] < 2 {
        return StemOutcome {
            stem: txt.to_string(),
            best: no_strip_candidate(len),
        };
    }

    let original_chars = prefix.chars[len];
    let noun = explore::explore_track_best(&txt, len, &NOUN_LAYERS, cfg, true, &prefix);
    let verb = explore::explore_track_best(&txt, len, &VERB_LAYERS, cfg, false, &prefix);

    let best = select_best(&noun, &verb, &txt, original_chars, &prefix, cfg);
    if best.steps == 0 {
        return StemOutcome {
            stem: txt.to_string(),
            best: no_strip_candidate(len),
        };
    }

    let mut lexeme = txt[..best.len as usize].to_string();
    // Mutation and elision repair rebuild a lemma from its inflected stem.
    // A stripped form that is already a lemma (негіз, клуб) must not be
    // "repaired" into негііз or клуп.
    let is_lemma = cfg.lexicon.as_ref().is_some_and(|lex| lex.contains(&lexeme));
    if !is_lemma {
        undo_sound_changes(&mut lexeme, &best, cfg.lexicon.as_ref());
    }

    if let Some(ref lex) = cfg.lexicon {
        lexeme = restore_lexicon_vowel(&txt, &lexeme, lex, &best);
    }

    StemOutcome { stem: lexeme, best }
}

fn is_inflectional_strip(best: &explore::Candidate) -> bool {
    best.steps > 0 && (best.nominal_inf > 0 || best.verbal_inf > 0)
}

fn latin_candidate_confident(
    latin: &LatinAnalysis,
    best: &explore::Candidate,
    stem_chars: i32,
    stem_syll: i32,
    lex_word_hit: bool,
    lex_stem_hit: bool,
) -> bool {
    if lex_word_hit || lex_stem_hit {
        return true;
    }
    if !is_inflectional_strip(best) || stem_chars < 3 {
        return false;
    }

    if latin.has_diacritic {
        return stem_syll >= 1;
    }
    if latin.has_q_or_w {
        return stem_syll >= 2;
    }
    stem_syll >= 2
}

fn latin_candidate_score(
    latin: &LatinAnalysis,
    best: &explore::Candidate,
    stem_chars: i32,
    stem_syll: i32,
    lex_word_hit: bool,
    lex_stem_hit: bool,
) -> i32 {
    let mut score: i32 = 0;
    if lex_stem_hit {
        score += 120;
    }
    if lex_word_hit {
        score += 80;
    }
    if is_inflectional_strip(best) {
        score += 35 + best.steps * 6;
    }
    if latin.has_diacritic {
        score += 12;
    } else if latin.has_q_or_w {
        score += 8;
    }

    score += stem_syll * 2;
    score + stem_chars.min(8)
}

fn stem_latin(latin: &LatinAnalysis, cfg: &StemConfig) -> Option<String> {
    let mut best_choice: Option<((i32, i32, i32, i32, i32, i32), String)> = None;

    for candidate in &latin.candidates {
        // Same fixed-point path as native Cyrillic input: transliterated
        // queries must land on the same stems the index was built with.
        let mut outcome = stem_cyrillic(candidate, cfg);
        // Without diacritics Latin loses the letters that a Russian keyboard
        // loses. Someone who types ğ or ñ can type the others too.
        if !latin.has_diacritic {
            outcome.stem = stem_word(candidate, Input::PlainLatin, cfg);
        }
        let stem_chars = utf8_char_count(&outcome.stem);
        let stem_syll = count_syllables(&outcome.stem);

        let (lex_word_hit, lex_stem_hit) = if let Some(ref lex) = cfg.lexicon {
            (lex.contains(candidate), lex.contains(&outcome.stem))
        } else {
            (false, false)
        };

        if !latin_candidate_confident(
            latin,
            &outcome.best,
            stem_chars,
            stem_syll,
            lex_word_hit,
            lex_stem_hit,
        ) {
            continue;
        }

        let key = (
            latin_candidate_score(
                latin,
                &outcome.best,
                stem_chars,
                stem_syll,
                lex_word_hit,
                lex_stem_hit,
            ),
            i32::from(lex_stem_hit),
            i32::from(lex_word_hit),
            outcome.best.steps,
            outcome.best.nominal_inf + outcome.best.verbal_inf,
            stem_chars,
        );

        let should_replace = best_choice
            .as_ref()
            .map_or(true, |(best_key, _)| key > *best_key);

        if should_replace {
            best_choice = Some((key, outcome.stem));
        }
    }

    best_choice.map(|(_, stem)| stem)
}

fn should_keep_input(
    candidate: &explore::Candidate,
    txt: &str,
    prefix: &PrefixTables,
    lex: &Lexicon,
) -> bool {
    if !lex.contains(txt) {
        return false;
    }
    let len = txt.len();
    let shallow_ambiguous = candidate.steps == 1 && prefix.syll[len] <= 2;
    // Any syllable loss on a dictionary-known input is suspicious. This
    // mirrors pick_best_scored: the old `syll >= 3` precondition let
    // 2-syllable lemmas be overstemmed on the lex-hit path.
    let lost_syllables = prefix.syll[candidate.len as usize] < prefix.syll[len];
    shallow_ambiguous || lost_syllables
}

fn select_best(
    noun: &ExploreResult,
    verb: &ExploreResult,
    txt: &str,
    original_chars: i32,
    prefix: &PrefixTables,
    cfg: &StemConfig,
) -> explore::Candidate {
    let scored = || pick_best_scored(noun, verb, txt, original_chars, prefix, &cfg.weights, cfg.lexicon.as_ref());

    let lex = match cfg.lexicon {
        Some(ref l) => l,
        None => return pick_best_scored(noun, verb, txt, original_chars, prefix, &cfg.weights, None),
    };

    if noun.best_lexhit.is_none() && verb.best_lexhit.is_none() {
        return scored();
    }

    match pick_best_lexhit(noun, verb, txt, original_chars, prefix, &cfg.weights) {
        Some(bl) if should_keep_input(&bl, txt, prefix, lex) => {
            explore::Candidate { len: txt.len() as i32, ..Default::default() }
        }
        Some(bl) => bl,
        None => scored(),
    }
}

fn undo_sound_changes(lexeme: &mut String, best: &explore::Candidate, lex: Option<&Lexicon>) {
    let needs_restore = best.nominal_inf > 0
        && best.last_suffix.map_or(false, |s| POSS_VOWEL_SUFFIXES.contains(&s));

    if needs_restore {
        *lexeme = explore::apply_elision_restore(&explore::apply_mutation(lexeme));
        return;
    }
    if let Some(root) = lex.and_then(|l| explore::voiced_verb_root(lexeme, best, l)) {
        *lexeme = root;
    }
}

fn pick_best_lexhit(
    noun: &ExploreResult,
    verb: &ExploreResult,
    txt: &str,
    original_chars: i32,
    prefix: &PrefixTables,
    weights: &PenaltyWeights,
) -> Option<explore::Candidate> {
    match (noun.best_lexhit, verb.best_lexhit) {
        (Some(nc), Some(vc)) => {
            let np = explore::candidate_penalty(&nc, txt, original_chars, false, prefix, weights);
            let vp = explore::candidate_penalty(&vc, txt, original_chars, true, prefix, weights);
            Some(if explore::candidate_beats(&vc, &nc, vp, np, prefix) { vc } else { nc })
        }
        (Some(c), None) | (None, Some(c)) => Some(c),
        (None, None) => None,
    }
}

fn pick_best_scored(
    noun: &ExploreResult,
    verb: &ExploreResult,
    txt: &str,
    original_chars: i32,
    prefix: &PrefixTables,
    weights: &PenaltyWeights,
    lexicon: Option<&Lexicon>,
) -> explore::Candidate {
    let np = explore::candidate_penalty(&noun.best_scored, txt, original_chars, false, prefix, weights);
    let vp = explore::candidate_penalty(&verb.best_scored, txt, original_chars, true, prefix, weights);

    let best = if explore::candidate_beats(&verb.best_scored, &noun.best_scored, vp, np, prefix) {
        &verb.best_scored
    } else {
        &noun.best_scored
    };

    let no_strip = explore::Candidate { len: txt.len() as i32, ..Default::default() };

    if let Some(lex) = lexicon {
        if lex.contains(txt) {
            let only_single_char = best.steps > 0 && best.single_char == best.steps;
            let lost_syllables = prefix.syll[best.len as usize] < prefix.syll[txt.len()];
            let hits_lex = explore::candidate_hits_lexicon(best, txt, lex);
            if !hits_lex || only_single_char || lost_syllables {
                return no_strip;
            }
        }
    }

    *best
}
