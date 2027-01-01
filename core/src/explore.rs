use std::collections::VecDeque;

use crate::lexicon::Lexicon;
use crate::rules::*;
use crate::text::*;
use crate::{PenaltyWeights, StemConfig, MAX_STEM_BYTES};

const QUEUE_MAX: usize = 1 << 18;
const PENALTY_NIK_DERIV: u8 = 1;
const PENALTY_FINAL_CONS: u8 = 2;

#[derive(Copy, Clone, Debug)]
pub struct Candidate {
    pub len: i32,
    pub steps: i32,
    pub nominal_inf: i32,
    pub verbal_inf: i32,
    pub deriv: i32,
    pub weak: i32,
    pub single_char: i32,
    pub penalty_flags: u8,
    pub last_suffix: Option<&'static str>,
    pub last_layer: i32,
}

impl Default for Candidate {
    fn default() -> Self {
        Self {
            len: 0,
            steps: 0,
            nominal_inf: 0,
            verbal_inf: 0,
            deriv: 0,
            weak: 0,
            single_char: 0,
            penalty_flags: 0,
            last_suffix: None,
            last_layer: 0,
        }
    }
}

#[derive(Copy, Clone, Debug)]
struct ExploreState {
    len: i32,
    state_idx: i32,
    c: Candidate,
}

#[derive(Clone, Debug)]
pub struct ExploreResult {
    pub best_scored: Candidate,
    pub best_lexhit: Option<Candidate>,
}

/// Match suffix only when it is strictly shorter than the word (mirrors C's
/// `kaz_ends_with_bytes_n` which returns false when `suffix_len >= len`).
#[inline]
fn sfx_shorter(s: &str, suffix: &str) -> bool {
    suffix.len() < s.len() && s.ends_with(suffix)
}

fn penalty_flags_at(word: &str, len: usize) -> u8 {
    let s = &word[..len];
    let mut f: u8 = 0;

    if len < 2 {
        return 0;
    }

    if sfx_shorter(s, "д") || sfx_shorter(s, "г") || sfx_shorter(s, "ғ") || sfx_shorter(s, "б") {
        f |= PENALTY_FINAL_CONS;
    }

    if len < 6 {
        return f;
    }

    if sfx_shorter(s, "дағ") || sfx_shorter(s, "дег")
        || sfx_shorter(s, "тағ") || sfx_shorter(s, "тег")
        || sfx_shorter(s, "нік") || sfx_shorter(s, "дік")
        || sfx_shorter(s, "тік")
    {
        f |= PENALTY_NIK_DERIV;
    }

    f
}

/// States already queued. A word reaches a few dozen of them, and scanning that
/// many integers is faster than hashing them.
struct Visited(Vec<u64>);

impl Visited {
    /// Returns false when `key` was there already.
    fn insert(&mut self, key: u64) -> bool {
        let new = !self.0.contains(&key);
        if new {
            self.0.push(key);
        }
        new
    }
}

/// `word.ends_with(suffix)` for a suffix from the rule tables. Nearly all of them
/// differ in the last letter, which is two bytes in UTF-8, so that is compared
/// first and without a call to memcmp.
#[inline]
fn ends_with_suffix(word: &str, suffix: &str) -> bool {
    let (w, s) = (word.as_bytes(), suffix.as_bytes());
    let (n, m) = (w.len(), s.len());
    if m < 2 {
        return w.ends_with(s);
    }
    n >= m && w[n - 1] == s[m - 1] && w[n - 2] == s[m - 2] && w.ends_with(s)
}

fn visit_key(len: i32, state_idx: i32, steps: i32) -> u64 {
    ((len as u64) << 32) | (((state_idx as u16) as u64) << 16) | ((steps as u16) as u64)
}

/// Negation and intentive suffixes (ма/ме, ба/бе, па/пе and the forms built on
/// them: -майды, -мақ, -бек, ...) pick their first consonant from the final
/// sound of the verb stem: м after vowels and л/р/й, б after voiced
/// obstruents and м/н/ң, п after voiceless ones. A mismatch (жәні+бек, әлі+бек) means the
/// letters belong to something else, typically a name in -бек.
fn negation_allomorph_ok(sfx: &str, base: &str) -> bool {
    let mut chars = sfx.chars();
    let first = chars.next();
    if !matches!(chars.next(), Some('а' | 'е')) {
        return true;
    }
    let Some(last) = utf8_last_cp(base) else {
        return false;
    };
    match (first, final_sound(last)) {
        (_, FinalSound::Unknown) => true,
        (Some('м'), FinalSound::Vocalic | FinalSound::Liquid) => true,
        (Some('б'), FinalSound::Voiced | FinalSound::Nasal) => true,
        (Some('п'), FinalSound::Voiceless) => true,
        (Some('м' | 'б' | 'п'), _) => false,
        _ => true,
    }
}

/// First-person -мын/-бын/-пын (and -мін/-бін/-пін) pick their consonant
/// like negation does, except that nasals take м (адаммын): м after vowels,
/// liquids and nasals, б after voiced obstruents, п after voiceless ones.
/// талап+ы+н must not be read as тала+бын.
fn person_allomorph_ok(sfx: &str, base: &str) -> bool {
    let mut chars = sfx.chars();
    let first = chars.next();
    if !matches!(chars.next(), Some('ы' | 'і')) {
        return true;
    }
    let Some(last) = utf8_last_cp(base) else {
        return false;
    };
    match (first, final_sound(last)) {
        (_, FinalSound::Unknown) => true,
        (Some('м'), FinalSound::Vocalic | FinalSound::Liquid | FinalSound::Nasal) => true,
        (Some('б'), FinalSound::Voiced) => true,
        (Some('п'), FinalSound::Voiceless) => true,
        (Some('м' | 'б' | 'п'), _) => false,
        _ => true,
    }
}

/// Is `form` a dictionary word of its own? The bare word is kept whole, so its
/// inflected forms have to stop at it as well: салдар+ы is not сал+дары, адам+ға
/// is not ада+м+ға. Entries such as негізі "basically" are a noun with a
/// possessive and do not count.
fn is_root_boundary(form: &str, lex: &Lexicon) -> bool {
    lex.contains(form)
        && !["сы", "сі", "ы", "і"]
            .iter()
            .any(|p| form.strip_suffix(p).is_some_and(|noun| lex.contains(noun)))
}

/// May `sfx` be cut from the dictionary word `root`? No noun ending may. A verb
/// keeps its negation and passive endings strippable, so жазбаған and жазылған
/// meet жаз and not жазба "a record", but a causative or reciprocal is a verb of
/// its own: өткіз "conduct" is not өт "pass".
fn strips_from_root(layer_id: i32, sfx: &str, root: &str, lex: &Lexicon) -> bool {
    match layer_id {
        LAYER_VVOICE => lex.is_verb_root(root) && matches!(sfx, "ыл" | "іл" | "ын" | "ін"),
        LAYER_VPERSON | LAYER_VTENSE | LAYER_VNEG => true,
        _ => false,
    }
}

fn layer_guard(layer_id: i32, sfx: &str, base: &str, steps_so_far: i32, lex: Option<&Lexicon>) -> bool {
    if matches!(layer_id, LAYER_VTENSE | LAYER_VNEG) && !negation_allomorph_ok(sfx, base) {
        return false;
    }
    if matches!(layer_id, LAYER_VPERSON | LAYER_PRED) && !person_allomorph_ok(sfx, base) {
        return false;
    }
    if layer_id == LAYER_VTENSE && matches!(sfx, "ты" | "ті") {
        return utf8_last_cp(base).map_or(false, takes_t_allomorph);
    }
    match layer_id {
        LAYER_CASE => {
            if sfx == "н" {
                return base.ends_with("сы") || base.ends_with("сі")
                    || base.ends_with("ы") || base.ends_with("і");
            }
            if sfx == "а" || sfx == "е" {
                const POSS_TAILS: &[&str] = &[
                    "ымыз", "іміз", "ыңыз", "іңіз",
                    "мыз", "міз", "ңыз", "ңіз",
                    "ым", "ім", "ың", "ің",
                    "сы", "сі", "ы", "і",
                ];
                if POSS_TAILS.iter().any(|t| base.ends_with(t)) {
                    return true;
                }
                if (base.ends_with("м") || base.ends_with("ң")) && !base.is_empty() {
                    if let Some(prev) = base.chars().rev().nth(1) {
                        return is_vowel(prev);
                    }
                }
                return false;
            }
            match utf8_last_cp(base) {
                Some(cp) => match sfx {
                    "ны" | "ні" => return is_vocalic(cp),
                    "ын" | "ін" | "ды" | "ді" => return !is_vocalic(cp),
                    // сайты is сайт+ы: after й the accusative is -ды.
                    "ты" | "ті" => return takes_t_allomorph(cp),
                    // Locative -та/-те is the т allomorph of -да/-де.
                    // After a vowel, liquid or nasal the letters are part of
                    // the word (айта, арта, жете are converbs of айт/арт/жет).
                    "та" | "те" => return takes_t_allomorph(cp),
                    "тың" | "тің" | "тан" | "тен" if !takes_t_allomorph(cp) => return false,
                    _ => {}
                },
                None => return false,
            }
        }
        LAYER_POSS => {
            // -дары is -дар and -ы in one rule, so it can jump over салдар.
            if let ("лары" | "лері" | "дары" | "дері" | "тары" | "тері", Some(lex)) = (sfx, lex) {
                let plural = &sfx[..sfx.len() - 'ы'.len_utf8()];
                let mut buf = [0u8; MAX_STEM_BYTES];
                if concat_on_stack(base, plural, &mut buf).is_some_and(|w| is_root_boundary(w, lex)) {
                    return false;
                }
            }
            if sfx == "м" || sfx == "ң" {
                return utf8_last_cp(base).map_or(false, |cp| is_vowel(cp));
            }
            // Patronymics (Төлегенұлы, Серікқызы) end in the fused words
            // ұлы/қызы, not in a possessive on a name. A base that is a word
            // itself (құл, бұлбұл) is an ordinary possessive.
            if sfx == "ы" {
                let patronymic = (base.ends_with("ұл") && utf8_char_count(base) > 2)
                    || (base.ends_with("қыз") && utf8_char_count(base) > 3);
                return !patronymic || lex.is_some_and(|l| l.contains(base));
            }
        }
        LAYER_VTENSE => match sfx {
            "у" => return utf8_char_count(base) >= 2 && count_syllables(base) >= 1,
            "й" => return steps_so_far > 0,
            "а" | "е" => return steps_so_far > 0 && count_syllables(base) >= 2,
            _ => {}
        },
        LAYER_VNEG => return utf8_char_count(base) >= 3,
        LAYER_VPERSON => {
            if matches!(sfx, "м" | "ң" | "қ" | "к") {
                return count_syllables(base) >= 2;
            }
        }
        LAYER_DERIV => {
            if matches!(sfx, "лық" | "лік" | "дық" | "дік" | "тық" | "тік") {
                return count_syllables(base) >= 2;
            }
            // -тай/-тей ("like X") is the т allomorph of -дай/-дей: after a
            // vowel, liquid, nasal or ж/з/ғ stem the same letters are part of a
            // word or name (Қарақытай, жазатайым).
            if matches!(sfx, "тай" | "тей") {
                return utf8_last_cp(base).map_or(false, takes_t_allomorph);
            }
            // Adjectival -лы/-лі ("having X"): only strip from bases that are
            // plausible standalone nominals, mirroring the -лық/-лік guard.
            // A dictionary base is plausible regardless of length (қарлы →
            // қар "snow"), otherwise require two syllables.
            if matches!(sfx, "лы" | "лі") {
                // Native stems do not end in ұ: -ұлы is the patronymic, and
                // peeling its -лы would leave a name stub (төлегенұ).
                if base.ends_with('ұ') {
                    return false;
                }
                return count_syllables(base) >= 2
                    || lex.is_some_and(|l| l.contains(base));
            }
            // Agent nouns -ушы/-уші: the base is a verb stem; require two
            // strong syllables so lexicalized professions on short verbs
            // stay whole (оқушы "pupil", жүргізуші "driver" via the valve).
            if matches!(sfx, "ушы" | "уші") {
                return count_strong_syllables(base) >= 2;
            }
        }
        _ => {}
    }
    true
}

fn next_state_idx(noun_track: bool, cur_idx: i32, layer_id: i32, suffix: &str) -> i32 {
    if !noun_track {
        if layer_id == LAYER_VVOICE {
            return 3;
        }
        return cur_idx + 1;
    }

    if layer_id == LAYER_DERIV
        && (suffix == "ндағы" || suffix == "ндегі"
            || suffix == "дағы" || suffix == "дегі"
            || suffix == "тағы" || suffix == "тегі")
    {
        return 2;
    }
    if layer_id == LAYER_DERIV {
        return 4;
    }
    cur_idx + 1
}

pub fn candidate_penalty(
    c: &Candidate,
    _word: &str,
    original_chars: i32,
    verb_track: bool,
    prefix: &PrefixTables,
    w: &PenaltyWeights,
) -> f64 {
    let chars = prefix.chars[c.len as usize];
    let syll = prefix.syll[c.len as usize];
    let removed = (original_chars - chars).max(0);
    let mut p: f64 = 0.0;

    if c.steps == 0 { p += w.w_no_strip; }
    if chars < 2 { p += w.w_short_char; }
    if syll < 1 { p += w.w_no_syll; }
    if chars == 2 { p += w.w_two_char; }
    if chars == 3 && syll == 1 { p += w.w_three_one; }

    p += c.deriv as f64 * w.w_deriv
        + c.weak as f64 * w.w_weak
        + c.single_char as f64 * w.w_single_char;

    if verb_track && c.verbal_inf > 0 && c.verbal_inf == c.weak {
        p += w.w_verb_all_weak;
    }

    if c.penalty_flags & PENALTY_NIK_DERIV != 0 { p += w.w_nik_deriv; }
    if c.penalty_flags & PENALTY_FINAL_CONS != 0 { p += w.w_final_cons; }

    p -= c.nominal_inf as f64 * w.w_nominal_inf
        + c.verbal_inf as f64 * w.w_verbal_inf
        + removed.min(10) as f64 * w.w_removed;

    if verb_track { p += w.w_verb_track; }

    p
}

pub fn candidate_beats(
    challenger: &Candidate,
    current: &Candidate,
    p_challenger: f64,
    p_current: f64,
    prefix: &PrefixTables,
) -> bool {
    #![allow(clippy::float_cmp)]
    if p_challenger != p_current {
        return p_challenger < p_current;
    }
    if challenger.deriv != current.deriv {
        return challenger.deriv < current.deriv;
    }
    if challenger.weak != current.weak {
        return challenger.weak < current.weak;
    }

    let inf_ch = challenger.nominal_inf + challenger.verbal_inf;
    let inf_cu = current.nominal_inf + current.verbal_inf;
    if inf_ch != inf_cu {
        return inf_ch > inf_cu;
    }

    let ch_ch = prefix.chars[challenger.len as usize];
    let ch_cu = prefix.chars[current.len as usize];
    ch_ch > ch_cu
}

pub(crate) fn concat_on_stack<'a>(a: &str, b: &str, buf: &'a mut [u8; MAX_STEM_BYTES]) -> Option<&'a str> {
    let total = a.len() + b.len();
    if total >= MAX_STEM_BYTES {
        return None;
    }
    buf[..a.len()].copy_from_slice(a.as_bytes());
    buf[a.len()..total].copy_from_slice(b.as_bytes());
    Some(std::str::from_utf8(&buf[..total]).unwrap())
}

/// Writes the (possibly) mutated copy of `s` into `buf`: final б/ғ/г devoiced
/// to п/қ/к, except г after a rounded vowel. All mutation pairs (б→п, ғ→қ, г→к) are 2-byte
/// Cyrillic ↔ 2-byte Cyrillic, so the length never changes.
fn mutated_on_stack<'a>(s: &str, buf: &'a mut [u8; MAX_STEM_BYTES]) -> Option<&'a str> {
    if s.len() >= MAX_STEM_BYTES {
        return None;
    }
    buf[..s.len()].copy_from_slice(s.as_bytes());

    let replacement: Option<&str> = if s.len() < 2 {
        None
    } else if s.ends_with('б') {
        Some("п")
    } else if s.ends_with('ғ') {
        Some("қ")
    } else if s.ends_with('г') {
        let base = &s[..s.len() - 'г'.len_utf8()];
        match utf8_last_cp(base) {
            Some('о' | 'ө' | 'ұ' | 'ү' | 'у') => None,
            _ => Some("к"),
        }
    } else {
        None
    };

    if let Some(rep) = replacement {
        let start = s.len() - rep.len();
        buf[start..s.len()].copy_from_slice(rep.as_bytes());
    }
    Some(std::str::from_utf8(&buf[..s.len()]).unwrap())
}

/// Writes the elision-restored form of `s` into `buf` if restoration
/// applies: ы/і put back before a final н/з that follows a consonant.
fn elision_restored_on_stack<'a>(s: &str, buf: &'a mut [u8; MAX_STEM_BYTES]) -> Option<&'a str> {
    let mut it = s.chars().rev();
    let last_cp = it.next()?;
    if last_cp != 'н' && last_cp != 'з' {
        return None;
    }
    let prev_cp = it.next()?;

    if (is_vowel(prev_cp) || is_loan_vowel(prev_cp)) && !(s.ends_with("уз") || s.ends_with("із")) {
        return None;
    }

    let lv = s.chars().filter(|&c| is_vowel(c)).last()?;
    let ins = if is_back_vowel(lv) { "ы" } else { "і" };

    let total = s.len() + ins.len();
    if total >= MAX_STEM_BYTES {
        return None;
    }
    let split = s.len() - last_cp.len_utf8();
    buf[..split].copy_from_slice(s[..split].as_bytes());
    buf[split..split + ins.len()].copy_from_slice(ins.as_bytes());
    buf[split + ins.len()..total].copy_from_slice(s[split..].as_bytes());
    Some(std::str::from_utf8(&buf[..total]).unwrap())
}

pub fn apply_mutation(s: &str) -> String {
    let mut buf = [0u8; MAX_STEM_BYTES];
    mutated_on_stack(s, &mut buf).unwrap_or(s).to_string()
}

pub fn apply_elision_restore(s: &str) -> String {
    let mut buf = [0u8; MAX_STEM_BYTES];
    elision_restored_on_stack(s, &mut buf).unwrap_or(s).to_string()
}

/// `stem` with its final consonant devoiced (ғ→қ, г→к, б→п), when that form
/// is a lexicon verb root.
fn devoiced_verb_root<'a>(stem: &str, buf: &'a mut [u8; MAX_STEM_BYTES], lex: &Lexicon) -> Option<&'a str> {
    let alt = mutated_on_stack(stem, buf)?;
    (alt != stem && lex.is_verb_root(alt)).then_some(alt)
}

/// A vowel-initial tense or converb suffix voices a stem-final қ/к/п
/// (соқ+ады → соғады, тап+у → табу), so the stem it was stripped from may
/// need devoicing before it matches the lexicon. Voice suffixes (-ыс, -ыл)
/// are left out: the noun track reads the same word as a nominal in -ыс
/// (соқтығыс "collision"), and devoicing past it would split соқтығысқан
/// from соқтығысты.
fn verb_suffix_voices_stem(c: &Candidate) -> bool {
    c.last_layer == LAYER_VTENSE
        && c.last_suffix
            .and_then(|s| s.chars().next())
            .is_some_and(is_vowel)
}

/// The lexicon verb root behind a verb-track candidate whose last stripped
/// suffix voiced the stem-final consonant (соғ → соқ).
pub fn voiced_verb_root(stem: &str, c: &Candidate, lex: &Lexicon) -> Option<String> {
    if !verb_suffix_voices_stem(c) {
        return None;
    }
    let mut buf = [0u8; MAX_STEM_BYTES];
    devoiced_verb_root(stem, &mut buf, lex).map(str::to_string)
}

fn try_append_vowel_check(stem: &str, suffix: &str, lexicon: &Lexicon) -> bool {
    if stem.is_empty() {
        return false;
    }
    let mut buf = [0u8; MAX_STEM_BYTES];
    match concat_on_stack(stem, suffix, &mut buf) {
        Some(trial) => lexicon.contains(trial),
        None => false,
    }
}

pub fn candidate_hits_lexicon(c: &Candidate, word: &str, lexicon: &Lexicon) -> bool {
    if c.len <= 0 || (c.len as usize) >= MAX_STEM_BYTES {
        return false;
    }

    let stem = &word[..c.len as usize];
    if lexicon.contains(stem) {
        return true;
    }

    if c.steps > 0 && c.nominal_inf > 0 {
        if let Some(last_sfx) = c.last_suffix {
            if POSS_VOWEL_SUFFIXES.contains(&last_sfx) {
                let mut buf_a = [0u8; MAX_STEM_BYTES];
                let mut buf_b = [0u8; MAX_STEM_BYTES];

                if let Some(alt) = mutated_on_stack(stem, &mut buf_a) {
                    if lexicon.contains(alt) {
                        return true;
                    }
                    if let Some(restored) = elision_restored_on_stack(alt, &mut buf_b) {
                        if lexicon.contains(restored) {
                            return true;
                        }
                    }
                }

                if let Some(restored) = elision_restored_on_stack(stem, &mut buf_a) {
                    if lexicon.contains(restored) {
                        return true;
                    }
                    if let Some(restored_mut) = mutated_on_stack(restored, &mut buf_b) {
                        if lexicon.contains(restored_mut) {
                            return true;
                        }
                    }
                }
            }
        }
    }

    if voiced_verb_root(stem, c, lexicon).is_some() {
        return true;
    }

    if c.steps < 2 {
        return false;
    }
    let last_cp = match utf8_last_cp(stem) {
        Some(cp) => cp,
        None => return false,
    };
    if is_vowel(last_cp) {
        return false;
    }

    // Harmony-neutral stems (glide-only vowels) try both vowel classes.
    let vowels: &[&str] = match strong_vowel_class(stem) {
        Some(true) => &["ы", "а"],
        Some(false) => &["і", "е"],
        None => &["ы", "і", "а", "е"],
    };

    for v in vowels {
        if try_append_vowel_check(stem, v, lexicon) {
            return true;
        }
    }

    let mut buf = [0u8; MAX_STEM_BYTES];
    if let Some(alt) = mutated_on_stack(stem, &mut buf) {
        for v in vowels {
            if try_append_vowel_check(alt, v, lexicon) {
                return true;
            }
        }
    }

    false
}

pub fn explore_track_best(
    word: &str,
    len: usize,
    layers: &[LayerDef],
    cfg: &StemConfig,
    noun_track: bool,
    prefix: &PrefixTables,
) -> ExploreResult {
    let nlayer = layers.len() as i32;
    let verb_track = !noun_track;
    let original_chars = prefix.chars[len];
    // visit_key packs steps into u16 and the C reference caps exploration
    // depth at 16; clamp here so any StemConfig consumer gets sane pruning.
    let max_steps = cfg.max_steps.clamp(1, 16);

    let mut queue: VecDeque<ExploreState> = VecDeque::with_capacity(32);
    let mut visit = Visited(Vec::with_capacity(64));

    let mut best_scored = Candidate {
        len: len as i32,
        penalty_flags: penalty_flags_at(word, len),
        ..Default::default()
    };
    let mut best_pen = candidate_penalty(
        &best_scored, word, original_chars, verb_track,
        prefix, &cfg.weights,
    );

    let mut best_lexhit: Option<Candidate> = None;
    let mut best_lex_pen: f64 = 0.0;

    visit.insert(visit_key(len as i32, 0, 0));
    queue.push_back(ExploreState {
        len: len as i32,
        state_idx: 0,
        c: Candidate {
            len: len as i32,
            penalty_flags: penalty_flags_at(word, len),
            ..Default::default()
        },
    });

    while let Some(st) = queue.pop_front() {
        if queue.len() > QUEUE_MAX {
            // Fail closed: a truncated BFS could report a wrong stem as
            // "best". Returning the input unchanged (understemming) is safe;
            // the C version raised a fatal error here, which would abort the
            // whole query inside PostgreSQL.
            return ExploreResult {
                best_scored: Candidate {
                    len: len as i32,
                    penalty_flags: penalty_flags_at(word, len),
                    ..Default::default()
                },
                best_lexhit: None,
            };
        }

        let cur_pen = candidate_penalty(
            &st.c, word, original_chars, verb_track,
            prefix, &cfg.weights,
        );

        if candidate_beats(&st.c, &best_scored, cur_pen, best_pen, prefix) {
            best_scored = st.c;
            best_pen = cur_pen;
        }

        if st.c.steps > 0 {
            if let Some(ref lex) = cfg.lexicon {
                if candidate_hits_lexicon(&st.c, word, lex) {
                    let dominated = best_lexhit
                        .as_ref()
                        .map_or(true, |prev| candidate_beats(&st.c, prev, cur_pen, best_lex_pen, prefix));
                    if dominated {
                        best_lexhit = Some(st.c);
                        best_lex_pen = cur_pen;
                    }
                }
            }
        }

        if st.state_idx >= nlayer || st.c.steps >= max_steps {
            continue;
        }
        let root_lex = cfg
            .lexicon
            .as_ref()
            .filter(|lex| st.c.steps > 0 && is_root_boundary(&word[..st.len as usize], lex));

        // Option 1: skip current layer
        {
            let next_idx = st.state_idx + 1;
            let key = visit_key(st.len, next_idx, st.c.steps);
            if visit.insert(key) {
                queue.push_back(ExploreState {
                    len: st.len,
                    state_idx: next_idx,
                    c: st.c,
                });
            }
        }

        let layer = &layers[st.state_idx as usize];
        if !cfg.derivation && layer.layer_id == LAYER_DERIV {
            continue;
        }

        // Option 2: strip a matching suffix
        for rule in layer.rules.iter() {
            let sfx_bytes = rule.suffix.len();
            let st_len = st.len as usize;
            if sfx_bytes == 0 || sfx_bytes >= st_len {
                continue;
            }
            if !ends_with_suffix(&word[..st_len], rule.suffix) {
                continue;
            }
            if root_lex.is_some_and(|lex| !strips_from_root(layer.layer_id, rule.suffix, &word[..st_len], lex)) {
                continue;
            }
            let base_len = st_len - sfx_bytes;
            if prefix.chars[base_len] < 2 {
                continue;
            }
            if prefix.syll[base_len] < 1 {
                continue;
            }
            if !prefix.harmony_ok_at(base_len, rule.harmony) {
                continue;
            }
            if !layer_guard(layer.layer_id, rule.suffix, &word[..base_len], st.c.steps, cfg.lexicon.as_ref()) {
                continue;
            }

            let new_state_idx = next_state_idx(noun_track, st.state_idx, layer.layer_id, rule.suffix);

            let mut new_c = st.c;
            new_c.len = base_len as i32;
            new_c.steps += 1;
            new_c.last_suffix = Some(rule.suffix);
            new_c.last_layer = layer.layer_id;
            if rule.weak { new_c.weak += 1; }
            new_c.penalty_flags = penalty_flags_at(word, base_len);
            if rule.sfx_chars == 1 { new_c.single_char += 1; }
            match layer.kind {
                1 => new_c.nominal_inf += 1,
                2 => new_c.verbal_inf += 1,
                _ => new_c.deriv += 1,
            }

            let key = visit_key(base_len as i32, new_state_idx, new_c.steps);
            if visit.insert(key) {
                queue.push_back(ExploreState {
                    len: base_len as i32,
                    state_idx: new_state_idx,
                    c: new_c,
                });
            }
        }
    }

    ExploreResult { best_scored, best_lexhit }
}

#[cfg(test)]
mod tests {
    use super::ends_with_suffix;

    #[test]
    fn the_quick_suffix_check_agrees_with_ends_with() {
        for word in ["", "a", "ба", "балаa", "кітаптар", "тар"] {
            for suffix in ["a", "а", "тар", "птар", "кітаптар", "лар", "ә"] {
                assert_eq!(ends_with_suffix(word, suffix), word.ends_with(suffix), "{word} {suffix}");
            }
        }
    }
}
