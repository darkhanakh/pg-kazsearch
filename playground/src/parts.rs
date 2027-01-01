//! Names the endings between a word and its stem, for display.
//!
//! The stemmer decides what the stem is. This only reads the letters after it
//! with the stemmer's own suffix tables, in the order that Kazakh grammar allows.

use kazsearch_core::rules::{
    LayerDef, LAYER_CASE, LAYER_DERIV, LAYER_PLUR, LAYER_POSS, LAYER_PRED, LAYER_VNEG, LAYER_VPERSON, LAYER_VTENSE,
    LAYER_VVOICE, NOUN_LAYERS, VERB_LAYERS,
};

/// A part of the word and its kind.
pub type Part<'a> = (&'a str, &'static str);

fn kind(layer: i32) -> &'static str {
    match layer {
        LAYER_PLUR => "plural",
        LAYER_POSS => "possessive",
        LAYER_CASE => "case",
        LAYER_PRED | LAYER_VPERSON => "person",
        LAYER_DERIV => "derivation",
        LAYER_VVOICE => "voice",
        LAYER_VNEG => "negation",
        LAYER_VTENSE => "verb",
        _ => "ending",
    }
}

/// Where an ending may stand: each one needs a higher rank than the one before
/// it. Word-forming and voice endings repeat.
fn rank(layer: i32) -> i32 {
    match layer {
        LAYER_DERIV | LAYER_VVOICE => 0,
        LAYER_PLUR | LAYER_VNEG => 1,
        LAYER_POSS | LAYER_VTENSE => 2,
        LAYER_CASE | LAYER_VPERSON => 3,
        _ => 4,
    }
}

/// -дағы "that is in" makes a noun form that takes noun endings again.
fn is_locative_adjective(suffix: &str) -> bool {
    matches!(suffix, "дағы" | "дегі" | "тағы" | "тегі" | "ндағы" | "ндегі")
}

/// A verb form that takes noun endings: барған+дар, баратын+ы, бару+ға.
fn is_verbal_noun(suffix: &str) -> bool {
    matches!(suffix, "ған" | "ген" | "қан" | "кен" | "атын" | "етін" | "йтын" | "йтін" | "тын" | "тін" | "у")
}

/// The tables have -лары as one rule. It is a plural and a possessive.
fn is_compound(suffix: &str) -> bool {
    matches!(suffix, "лары" | "лері" | "дары" | "дері" | "тары" | "тері")
}

/// The fewest endings that spell `tail`.
fn endings<'a>(tail: &'a str, layers: &[LayerDef], from: i32, depth: usize) -> Option<Vec<Part<'a>>> {
    if tail.is_empty() {
        return Some(Vec::new());
    }
    if depth == 0 {
        return None;
    }
    let mut best: Option<Vec<Part<'a>>> = None;
    for layer in layers {
        let locative = |suffix: &str| layer.layer_id == LAYER_DERIV && is_locative_adjective(suffix);
        for rule in layer.rules.iter().filter(|rule| !is_compound(rule.suffix)) {
            let Some(rest) = tail.strip_prefix(rule.suffix) else { continue };
            let place = if locative(rule.suffix) { 3 } else { rank(layer.layer_id) };
            if place < from {
                continue;
            }
            let found = if locative(rule.suffix) {
                endings(rest, NOUN_LAYERS, 1, depth - 1)
            } else {
                let next = if place == 0 { 0 } else { place + 1 };
                let same = endings(rest, layers, next, depth - 1);
                let noun = (layer.layer_id == LAYER_VTENSE && is_verbal_noun(rule.suffix))
                    .then(|| endings(rest, NOUN_LAYERS, 1, depth - 1))
                    .flatten();
                [same, noun].into_iter().flatten().min_by_key(Vec::len)
            };
            if let Some(mut found) = found {
                if best.as_ref().is_none_or(|b| found.len() + 1 < b.len()) {
                    found.insert(0, (&tail[..rule.suffix.len()], kind(layer.layer_id)));
                    best = Some(found);
                }
            }
        }
    }
    best
}

/// Length of the stem as the word spells it: кітаб for кітап, мұрн for мұрын.
fn root_len(word: &str, stem: &str) -> Option<usize> {
    if word.starts_with(stem) {
        return Some(stem.len());
    }
    let (cut, last) = stem.char_indices().next_back()?;
    let voiced = match last {
        'п' => "б",
        'қ' => "ғ",
        'к' => "г",
        'н' | 'з' => {
            let (vowel, _) = stem[..cut].char_indices().next_back()?;
            let elided = format!("{}{last}", &stem[..vowel]);
            return word.starts_with(&elided).then_some(elided.len());
        }
        _ => return None,
    };
    word.strip_prefix(&stem[..cut])?.starts_with(voiced).then_some(cut + voiced.len())
}

/// `word` as its root and its endings. None when it has no endings or does not
/// begin with the stem.
pub fn split<'a>(word: &'a str, stem: &str, is_verb: bool) -> Option<Vec<Part<'a>>> {
    let root = root_len(word, stem).filter(|&root| root < word.len())?;
    let (root, tail) = word.split_at(root);
    let noun = endings(tail, NOUN_LAYERS, 0, 8);
    let verb = endings(tail, VERB_LAYERS, 0, 8);
    let named = if is_verb { verb.or(noun) } else { noun.or(verb) };
    let mut parts = vec![(root, "root")];
    parts.extend(named.unwrap_or_else(|| vec![(tail, "ending")]));
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(word: &str, stem: &str, is_verb: bool) -> String {
        let parts = split(word, stem, is_verb).unwrap_or_default();
        parts.iter().map(|(text, kind)| format!("{text}:{kind}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn noun_endings() {
        // "from your villages"
        assert_eq!(
            shown("ауылдарыңыздан", "ауыл", false),
            "ауыл:root дар:plural ыңыз:possessive дан:case"
        );
        assert_eq!(shown("аралдарынан", "арал", false), "арал:root дар:plural ы:possessive нан:case");
        assert_eq!(shown("мектептеріміздегі", "мектеп", false), "мектеп:root тер:plural іміз:possessive дегі:derivation");
        assert_eq!(shown("кітабы", "кітап", false), "кітаб:root ы:possessive");
        assert_eq!(shown("мұрнын", "мұрын", false), "мұрн:root ын:case");
    }

    #[test]
    fn verb_endings() {
        assert_eq!(shown("жазылмаған", "жаз", true), "жаз:root ыл:voice ма:negation ған:verb");
        assert_eq!(shown("барғандар", "бар", true), "бар:root ған:verb дар:plural");
    }

    #[test]
    fn words_that_do_not_split() {
        assert_eq!(split("арал", "арал", false), None);
        assert_eq!(split("docker", "докер", false), None);
        assert_eq!(shown("аралхх", "арал", false), "арал:root хх:ending");
    }
}
