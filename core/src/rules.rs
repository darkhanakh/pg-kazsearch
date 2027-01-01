pub const HARM_ANY: u8 = 0;
pub const HARM_BACK: u8 = 1;
pub const HARM_FRONT: u8 = 2;

pub const LAYER_PRED: i32 = 1;
pub const LAYER_CASE: i32 = 2;
pub const LAYER_POSS: i32 = 3;
pub const LAYER_PLUR: i32 = 4;
pub const LAYER_DERIV: i32 = 5;
pub const LAYER_VPERSON: i32 = 11;
pub const LAYER_VTENSE: i32 = 12;
pub const LAYER_VNEG: i32 = 13;
pub const LAYER_VVOICE: i32 = 14;

const fn const_char_count(s: &str) -> i32 {
    let b = s.as_bytes();
    let mut i = 0;
    let mut count = 0i32;
    while i < b.len() {
        if b[i] & 0b1100_0000 != 0b1000_0000 {
            count += 1;
        }
        i += 1;
    }
    count
}

#[derive(Copy, Clone, Debug)]
pub struct SuffixRule {
    pub suffix: &'static str,
    pub sfx_chars: i32,
    pub harmony: u8,
    pub weak: bool,
}

#[derive(Clone, Debug)]
pub struct LayerDef {
    pub rules: &'static [SuffixRule],
    pub layer_id: i32,
    pub repeat: bool,
    pub kind: i32, // 1=nominal_inf, 2=verbal_inf, 3=deriv
    /// For each value of the low six bits of a last byte, the rules whose suffix
    /// ends in it. Bit `i` stands for `rules[i]`. In UTF-8 those bits tell nearly
    /// all Kazakh letters apart.
    by_last_byte: [u64; 64],
}

impl LayerDef {
    /// Panics, at compile time for a `static`, when there are more than 64 rules or
    /// a suffix is empty.
    pub const fn new(rules: &'static [SuffixRule], layer_id: i32, repeat: bool, kind: i32) -> Self {
        assert!(rules.len() <= u64::BITS as usize);
        let mut by_last_byte = [0; 64];
        let mut i = 0;
        while i < rules.len() {
            let suffix = rules[i].suffix.as_bytes();
            by_last_byte[(suffix[suffix.len() - 1] & 63) as usize] |= 1 << i;
            i += 1;
        }
        Self { rules, layer_id, repeat, kind, by_last_byte }
    }

    /// The rules whose suffix may end `word`, in the order of the table. The caller
    /// still has to compare the whole suffix.
    pub(crate) fn rules_for(&self, word: &str) -> impl Iterator<Item = &'static SuffixRule> {
        let rules = self.rules;
        let mut left = word.as_bytes().last().map_or(0, |byte| self.by_last_byte[(byte & 63) as usize]);
        std::iter::from_fn(move || {
            let rule = rules.get(left.trailing_zeros() as usize)?;
            left &= left - 1;
            Some(rule)
        })
    }
}

macro_rules! sfx {
    ($s:expr, $h:expr, 0) => { SuffixRule { suffix: $s, sfx_chars: const_char_count($s), harmony: $h, weak: false } };
    ($s:expr, $h:expr, 1) => { SuffixRule { suffix: $s, sfx_chars: const_char_count($s), harmony: $h, weak: true } };
}

static PRED_RULES: &[SuffixRule] = &[
    sfx!("сыңдар", HARM_ANY, 0), sfx!("сіңдер", HARM_ANY, 0), sfx!("сыздар", HARM_ANY, 0), sfx!("сіздер", HARM_ANY, 0),
    sfx!("сыз", HARM_BACK, 0), sfx!("сіз", HARM_FRONT, 0), sfx!("сың", HARM_BACK, 0), sfx!("сің", HARM_FRONT, 0),
    sfx!("мын", HARM_BACK, 0), sfx!("мін", HARM_FRONT, 0), sfx!("бын", HARM_BACK, 0), sfx!("бін", HARM_FRONT, 0),
    sfx!("пын", HARM_BACK, 0), sfx!("пін", HARM_FRONT, 0), sfx!("мыз", HARM_BACK, 0), sfx!("міз", HARM_FRONT, 0),
];

static CASE_RULES: &[SuffixRule] = &[
    sfx!("ның", HARM_BACK, 0), sfx!("нің", HARM_FRONT, 0), sfx!("дың", HARM_BACK, 0),
    sfx!("дің", HARM_FRONT, 0), sfx!("тың", HARM_BACK, 0), sfx!("тің", HARM_FRONT, 0), sfx!("нан", HARM_BACK, 0),
    sfx!("нен", HARM_FRONT, 0), sfx!("дан", HARM_BACK, 0), sfx!("ден", HARM_FRONT, 0), sfx!("тан", HARM_BACK, 0),
    sfx!("тен", HARM_FRONT, 0), sfx!("нда", HARM_BACK, 0), sfx!("нде", HARM_FRONT, 0), sfx!("бен", HARM_ANY, 0),
    sfx!("пен", HARM_ANY, 0), sfx!("мен", HARM_ANY, 0), sfx!("ға", HARM_BACK, 0), sfx!("ге", HARM_FRONT, 0),
    sfx!("қа", HARM_BACK, 0), sfx!("ке", HARM_FRONT, 0), sfx!("на", HARM_BACK, 0), sfx!("не", HARM_FRONT, 0),
    sfx!("ңа", HARM_BACK, 0), sfx!("ңе", HARM_FRONT, 0), sfx!("ны", HARM_BACK, 0), sfx!("ні", HARM_FRONT, 0),
    sfx!("а", HARM_BACK, 1), sfx!("е", HARM_FRONT, 1), sfx!("ды", HARM_BACK, 0), sfx!("ді", HARM_FRONT, 0), sfx!("ты", HARM_BACK, 0), sfx!("ті", HARM_FRONT, 0),
    sfx!("ын", HARM_BACK, 0), sfx!("ін", HARM_FRONT, 0), sfx!("да", HARM_BACK, 0), sfx!("де", HARM_FRONT, 0),
    sfx!("та", HARM_BACK, 0), sfx!("те", HARM_FRONT, 0), sfx!("н", HARM_ANY, 1),
];

static POSS_RULES: &[SuffixRule] = &[
    sfx!("ымыз", HARM_BACK, 0), sfx!("іміз", HARM_FRONT, 0), sfx!("ыңыз", HARM_BACK, 0), sfx!("іңіз", HARM_FRONT, 0),
    sfx!("лары", HARM_BACK, 0), sfx!("лері", HARM_FRONT, 0), sfx!("дары", HARM_BACK, 0), sfx!("дері", HARM_FRONT, 0),
    sfx!("тары", HARM_BACK, 0), sfx!("тері", HARM_FRONT, 0), sfx!("мыз", HARM_BACK, 0), sfx!("міз", HARM_FRONT, 0),
    sfx!("ңыз", HARM_BACK, 0), sfx!("ңіз", HARM_FRONT, 0), sfx!("сы", HARM_BACK, 1), sfx!("сі", HARM_FRONT, 1),
    sfx!("ым", HARM_BACK, 0), sfx!("ім", HARM_FRONT, 0), sfx!("ың", HARM_BACK, 0), sfx!("ің", HARM_FRONT, 0),
    sfx!("ы", HARM_BACK, 1), sfx!("і", HARM_FRONT, 1), sfx!("м", HARM_ANY, 1), sfx!("ң", HARM_ANY, 1),
];

static PLUR_RULES: &[SuffixRule] = &[
    sfx!("дар", HARM_BACK, 0), sfx!("дер", HARM_FRONT, 0), sfx!("лар", HARM_BACK, 0),
    sfx!("лер", HARM_FRONT, 0), sfx!("тар", HARM_BACK, 0), sfx!("тер", HARM_FRONT, 0),
];

static DERIV_RULES: &[SuffixRule] = &[
    sfx!("ндағы", HARM_BACK, 0), sfx!("ндегі", HARM_FRONT, 0), sfx!("дағы", HARM_BACK, 0), sfx!("дегі", HARM_FRONT, 0),
    sfx!("тағы", HARM_BACK, 0), sfx!("тегі", HARM_FRONT, 0), sfx!("нікі", HARM_ANY, 1), sfx!("дікі", HARM_ANY, 1),
    sfx!("тікі", HARM_ANY, 1),
    sfx!("ырақ", HARM_BACK, 0), sfx!("ірек", HARM_FRONT, 0), sfx!("рақ", HARM_BACK, 0), sfx!("рек", HARM_FRONT, 0),
    sfx!("лау", HARM_BACK, 0), sfx!("леу", HARM_FRONT, 0), sfx!("дау", HARM_BACK, 0), sfx!("деу", HARM_FRONT, 0),
    sfx!("тау", HARM_BACK, 0), sfx!("теу", HARM_FRONT, 0), sfx!("лы", HARM_BACK, 1), sfx!("лі", HARM_FRONT, 1),
    sfx!("лық", HARM_BACK, 0), sfx!("лік", HARM_FRONT, 0),
    sfx!("дық", HARM_BACK, 0), sfx!("дік", HARM_FRONT, 0), sfx!("тық", HARM_BACK, 0), sfx!("тік", HARM_FRONT, 0),
    sfx!("ушы", HARM_BACK, 1), sfx!("уші", HARM_FRONT, 1),
    sfx!("шы", HARM_BACK, 1), sfx!("ші", HARM_FRONT, 1), sfx!("ша", HARM_BACK, 1), sfx!("ше", HARM_FRONT, 1),
    sfx!("сыз", HARM_BACK, 0), sfx!("сіз", HARM_FRONT, 0), sfx!("ғы", HARM_BACK, 1), sfx!("гі", HARM_FRONT, 1),
    sfx!("ншы", HARM_BACK, 0), sfx!("нші", HARM_FRONT, 0), sfx!("дай", HARM_BACK, 0), sfx!("дей", HARM_FRONT, 0),
    sfx!("тай", HARM_BACK, 0), sfx!("тей", HARM_FRONT, 0), sfx!("ба", HARM_BACK, 1), sfx!("бе", HARM_FRONT, 1),
];

static VPERSON_RULES: &[SuffixRule] = &[
    sfx!("сыңдар", HARM_ANY, 0), sfx!("сіңдер", HARM_ANY, 0), sfx!("сыздар", HARM_BACK, 0), sfx!("сіздер", HARM_FRONT, 0),
    sfx!("мыз", HARM_BACK, 0), sfx!("міз", HARM_FRONT, 0), sfx!("сыз", HARM_BACK, 0), sfx!("сіз", HARM_FRONT, 0),
    sfx!("сың", HARM_BACK, 0), sfx!("сің", HARM_FRONT, 0), sfx!("мын", HARM_BACK, 0), sfx!("мін", HARM_FRONT, 0),
    sfx!("бын", HARM_BACK, 0), sfx!("бін", HARM_FRONT, 0), sfx!("пын", HARM_BACK, 0), sfx!("пін", HARM_FRONT, 0),
    sfx!("м", HARM_ANY, 1), sfx!("ң", HARM_ANY, 1), sfx!("қ", HARM_BACK, 1), sfx!("к", HARM_FRONT, 1),
];

static VTENSE_RULES: &[SuffixRule] = &[
    sfx!("майды", HARM_BACK, 0), sfx!("мейді", HARM_FRONT, 0), sfx!("байды", HARM_BACK, 0), sfx!("бейді", HARM_FRONT, 0),
    sfx!("пайды", HARM_BACK, 0), sfx!("пейді", HARM_FRONT, 0), sfx!("атын", HARM_BACK, 0), sfx!("етін", HARM_FRONT, 0),
    sfx!("йтын", HARM_BACK, 0), sfx!("йтін", HARM_FRONT, 0), sfx!("ыпты", HARM_BACK, 0), sfx!("іпті", HARM_FRONT, 0),
    sfx!("пты", HARM_BACK, 0), sfx!("пті", HARM_FRONT, 0), sfx!("йды", HARM_ANY, 0), sfx!("йді", HARM_ANY, 0),
    sfx!("ады", HARM_BACK, 0), sfx!("еді", HARM_FRONT, 0), sfx!("ған", HARM_BACK, 0), sfx!("ген", HARM_FRONT, 0),
    sfx!("қан", HARM_BACK, 0), sfx!("кен", HARM_FRONT, 0), sfx!("май", HARM_BACK, 0), sfx!("мей", HARM_FRONT, 0),
    sfx!("саң", HARM_BACK, 0), sfx!("сең", HARM_FRONT, 0), sfx!("сақ", HARM_BACK, 0), sfx!("сек", HARM_FRONT, 0),
    sfx!("тын", HARM_BACK, 0), sfx!("тін", HARM_FRONT, 0), sfx!("мақ", HARM_BACK, 0), sfx!("мек", HARM_FRONT, 0),
    sfx!("бақ", HARM_BACK, 0), sfx!("бек", HARM_FRONT, 0), sfx!("пақ", HARM_BACK, 0), sfx!("пек", HARM_FRONT, 0),
    sfx!("ды", HARM_BACK, 0), sfx!("ді", HARM_FRONT, 0), sfx!("ты", HARM_BACK, 0), sfx!("ті", HARM_FRONT, 0),
    sfx!("ып", HARM_BACK, 0), sfx!("іп", HARM_FRONT, 0), sfx!("са", HARM_BACK, 0), sfx!("се", HARM_FRONT, 0),
    sfx!("у", HARM_ANY, 1), sfx!("й", HARM_ANY, 1), sfx!("а", HARM_BACK, 1), sfx!("е", HARM_FRONT, 1),
];

static VNEG_RULES: &[SuffixRule] = &[
    sfx!("ма", HARM_BACK, 0), sfx!("ме", HARM_FRONT, 0), sfx!("ба", HARM_BACK, 0),
    sfx!("бе", HARM_FRONT, 0), sfx!("па", HARM_BACK, 0), sfx!("пе", HARM_FRONT, 0),
];

static VVOICE_RULES: &[SuffixRule] = &[
    sfx!("қыз", HARM_BACK, 0), sfx!("кіз", HARM_FRONT, 0), sfx!("ғыз", HARM_BACK, 0), sfx!("гіз", HARM_FRONT, 0),
    sfx!("тыр", HARM_BACK, 0), sfx!("тір", HARM_FRONT, 0), sfx!("дыр", HARM_BACK, 0), sfx!("дір", HARM_FRONT, 0),
    sfx!("ыл", HARM_BACK, 0), sfx!("іл", HARM_FRONT, 0), sfx!("ыс", HARM_BACK, 0), sfx!("іс", HARM_FRONT, 0),
    sfx!("ын", HARM_BACK, 0), sfx!("ін", HARM_FRONT, 0),
];

pub static NOUN_LAYERS: &[LayerDef] = &[
    LayerDef::new(PRED_RULES, LAYER_PRED, false, 1),
    LayerDef::new(CASE_RULES, LAYER_CASE, false, 1),
    LayerDef::new(POSS_RULES, LAYER_POSS, false, 1),
    LayerDef::new(PLUR_RULES, LAYER_PLUR, false, 1),
    LayerDef::new(DERIV_RULES, LAYER_DERIV, true, 3),
];

pub static VERB_LAYERS: &[LayerDef] = &[
    LayerDef::new(VPERSON_RULES, LAYER_VPERSON, false, 2),
    LayerDef::new(VTENSE_RULES, LAYER_VTENSE, false, 2),
    LayerDef::new(VNEG_RULES, LAYER_VNEG, false, 2),
    LayerDef::new(VVOICE_RULES, LAYER_VVOICE, true, 2),
];

pub static POSS_VOWEL_SUFFIXES: &[&str] = &[
    "ы", "і", "сы", "сі", "ым", "ім", "ың", "ің", "ымыз", "іміз", "ыңыз", "іңіз",
];

/// True when `tail` decomposes entirely into inflectional noun suffixes in
/// stripping order (case, then possessive, then plural), ignoring harmony.
pub fn is_nominal_suffix_chain(tail: &str) -> bool {
    fn walk(tail: &str, from_layer: usize) -> bool {
        if tail.is_empty() {
            return true;
        }
        NOUN_LAYERS
            .iter()
            .enumerate()
            .skip(from_layer)
            .filter(|(_, layer)| layer.kind == 1)
            .any(|(i, layer)| {
                let next = if layer.repeat { i } else { i + 1 };
                layer
                    .rules
                    .iter()
                    .any(|r| tail.ends_with(r.suffix) && walk(&tail[..tail.len() - r.suffix.len()], next))
            })
    }
    walk(tail, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The order matters, because the first of two equal candidates wins.
    #[test]
    fn the_letter_index_misses_no_rule_and_keeps_the_order() {
        let suffixes = NOUN_LAYERS.iter().chain(VERB_LAYERS).flat_map(|layer| layer.rules).map(|rule| rule.suffix);
        let words = suffixes.flat_map(|suffix| [suffix.to_string(), format!("бала{suffix}")]);
        for word in words.chain(["", "a", "бала", "көз", "ғ", "😀"].map(String::from)) {
            for layer in NOUN_LAYERS.iter().chain(VERB_LAYERS) {
                let all: Vec<&str> = layer.rules.iter().map(|r| r.suffix).filter(|s| word.ends_with(s)).collect();
                let indexed: Vec<&str> = layer.rules_for(&word).map(|r| r.suffix).filter(|s| word.ends_with(s)).collect();
                assert_eq!(all, indexed, "{word} in layer {}", layer.layer_id);
            }
        }
    }
}
