#!/usr/bin/env python3
"""Find words that a Snowball stemmer gets wrong, without waiting for a person to notice.

voc.txt and output.txt cannot show a mistake, because the stemmer wrote
output.txt.  This script compares the stemmer with the Apertium Kazakh grammar,
which lists the possible dictionary forms of a word, on every word of the
KazQAD Wikipedia passages and of the news corpus.  It reports two mistakes:

  split   forms of one noun or adjective get different stems
          (кеңес -> кеңес, кеңесінің -> кеңе)
  merged  unrelated dictionary words get the same stem
          (өзге "other" -> өз "self")

Mistakes are grouped by dictionary word and by pattern.  A pattern shared by
many words may be a wrong rule, but the shape of a word often cannot decide:
сапалы is сапа + -лы, and ауылы is ауыл + -ы.  Run `gate` on every change.  It
fails when a fix breaks more words than it repairs, and names them.

The UD Kazakh treebank, annotated by people, is a second check that does not
depend on Apertium.

    python3 snowball/audit_stems.py report --sbl snowball/kazakh.sbl
    python3 snowball/audit_stems.py report --sbl new.sbl --words "ойыншы тегін"
    python3 snowball/audit_stems.py gate --sbl new.sbl --against snowball/kazakh.sbl

Needs `uv` (it runs hfst under Python 3.12) and the KazQAD files that
`just eval-kazqad` downloads.  Apertium is GPL and is only used to check.
"""
import argparse
import glob
import gzip
import json
import os
import pickle
import re
import subprocess
import sys
import urllib.request
from collections import Counter, defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import eval_snowball as ev  # noqa: E402

CACHE = os.path.join(ev.ROOT, ".cache", "audit")
APERTIUM = "https://raw.githubusercontent.com/apertium/apertium-kaz/0d82c015ddee75a743e4184b8c7ce9c388576b13/"
TREEBANK = "https://raw.githubusercontent.com/UniversalDependencies/UD_Kazakh-KTB/{sha}/"
TREEBANK_SHA = "f9637aba6a49f2322cf33d4e678bab64e6e72ab8"
FILES = {
    "apertium-kaz.kaz.lexc": APERTIUM, "apertium-kaz.kaz.twol": APERTIUM,
    "kk_ktb-ud-test.conllu": TREEBANK.format(sha=TREEBANK_SHA),
    "kk_ktb-ud-train.conllu": TREEBANK.format(sha=TREEBANK_SHA),
}

ANALYSE = r"""
import hfst, pickle, sys
d = sys.argv[1]
hfst.set_default_fst_type(hfst.ImplementationType.TROPICAL_OPENFST_TYPE)
g = hfst.compile_lexc_file(d + '/apertium-kaz.kaz.lexc', verbosity=0)
hfst.compile_twolc_file(d + '/apertium-kaz.kaz.twol', d + '/twol.hfst', resolve_left_conflicts=True)
s = hfst.HfstInputStream(d + '/twol.hfst')
rules = []
while not s.is_eof():
    rules.append(s.read())
g.compose_intersect(tuple(rules))
g.invert()
g.minimize()
g.lookup_optimize()
out = {}
for w in open(d + '/words.txt', encoding='utf-8').read().split():
    r = {a for f in {w, w.capitalize(), w.upper()} for a, _ in g.lookup(f)}
    if r:
        out[w] = sorted(r)
pickle.dump(out, open(d + '/readings.pkl', 'wb'))
"""

WORD = re.compile(r"[^\W\d_]+")
READING = re.compile(r"^(.*?)<([a-z0-9]+)>([^+]*)")
NOMINAL = {"n", "np", "adj", "num", "adv", "post"}
# Endings the algorithm leaves on by design, so a form that has one is not a split.
KEPT = re.compile(r"<(px1sg|px2sg|px1pl|px2pl|px2frm|sim|priv|attr|cog|pat)>")
NOUNS, VERBS = {"n", "np", "adj", "num"}, {"v", "vaux"}


def chain(*endings):
    return re.compile("(?:" + "|".join(" ".join(endings).split()) + "){1,3}")


# What may stand between two dictionary words for one to count as derived from the other.
NOUN_TO_NOUN = chain("лық лік дық дік тық тік шы ші лы лі ды ді ты ті сыз сіз ғы гі қы кі ша ше шыл шіл дай дей тай тей",
                     "лас лес дас дес тас тес дағы дегі тағы тегі рақ рек хана кер гер паз ншы нші ыншы інші")
NOUN_TO_VERB = chain("ла ле да де та те лан лен дан ден тан тен лас лес дас дес тас тес лат лет дат дет ай ей й ар ер",
                     "ыл іл л ын ін н ыс іс с т тыр тір дыр дір")
VERB_TO_VERB = chain("ыл іл л ын ін н ыс іс с т тыр тір дыр дір қыз кіз ғыз гіз ма ме ба бе па пе")
VERB_TO_NOUN = chain("ыл іл л ын ін н ыс іс с т тыр тір дыр дір у ушы уші уыш уіш ма ме ба бе па пе ым ім м қ к ық ік ақ ек",
                     "ғыш гіш қыш кіш ғы гі қы кі ған ген қан кен ынды інді нды нді лы лі лық лік ш ыш іш")
UNVOICED = {"б": "п", "ғ": "қ", "г": "к", "у": "п"}


def related(a, b, pos):
    """Is one dictionary word plausibly derived from the other?"""
    if len(a) > len(b):
        a, b = b, a
    head, rest = b[:len(a)], b[len(a):]
    if head != a and not (head[:-1] == a[:-1] and UNVOICED.get(head[-1:]) == a[-1:]):
        return False
    if not rest or len(a) >= 5:
        return True
    return any(table.fullmatch(rest) for table, x, y in (
        (NOUN_TO_NOUN, NOUNS, NOUNS), (NOUN_TO_VERB, NOUNS, VERBS),
        (VERB_TO_VERB, VERBS, VERBS), (VERB_TO_NOUN, VERBS, NOUNS)) if pos[a] & x and pos[b] & y)


def load():
    os.makedirs(CACHE, exist_ok=True)
    path = os.path.join(CACHE, "data.pkl")
    if os.path.exists(path):
        return pickle.load(open(path, "rb"))
    for name, base in FILES.items():
        if not os.path.exists(os.path.join(CACHE, name)):
            urllib.request.urlretrieve(base + name, os.path.join(CACHE, name))
    wiki, news, seen = Counter(), Counter(), set()
    parts = sorted(glob.glob(os.path.join(ev.ROOT, ".cache", "kazqad", "corpus", "*.gz")))
    if not parts:
        sys.exit("no KazQAD corpus in .cache/kazqad; run `just eval-kazqad` first")
    for part in parts:
        with gzip.open(part, "rt", encoding="utf-8") as f:
            for line in f:
                text = json.loads(line)["text"]
                if text not in seen:
                    seen.add(text)
                    wiki.update(WORD.findall(text.lower()))
    with open(ev.CORPUS, encoding="utf-8") as f:
        for line in f:
            doc = json.loads(line)
            news.update(WORD.findall((doc["title"] + " " + doc["body"]).lower()))
    gold = []
    for name in FILES:
        if name.endswith(".conllu"):
            for line in open(os.path.join(CACHE, name), encoding="utf-8"):
                c = line.split("\t")
                if len(c) == 10 and WORD.fullmatch(c[1]) and WORD.fullmatch(c[2]):
                    gold.append((c[1].lower(), c[2].lower(), c[3]))
    words = sorted(w for w in set(wiki) | set(news) if re.fullmatch(r"[\u0400-\u04ff]{1,40}", w))
    with open(os.path.join(CACHE, "words.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(words))
    subprocess.run(["uv", "run", "-q", "--no-project", "--python", "3.12", "--with", "hfst==3.16.0.1",
                    "python", "-c", ANALYSE, CACHE], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    readings = pickle.load(open(os.path.join(CACHE, "readings.pkl"), "rb"))
    parsed = {}
    for w, analyses in readings.items():
        r = {(m[1].lower(), m[2], m[3]) for m in map(READING.match, analyses) if m and m[1]}
        if r:
            parsed[w] = r
    data = {"wiki": wiki, "news": news, "gold": gold, "readings": parsed}
    pickle.dump(data, open(path, "wb"))
    return data


def resolve(parsed, freq, gold):
    """Pick one dictionary word per form where there is evidence, else keep all of them.

    The treebank decides for the forms that it contains.  Elsewhere the
    dictionary word must be ten times as common as the next one, counted on
    forms that have only one reading (адамның is адам, not the rare ада).
    """
    seen = defaultdict(Counter)
    for form, lemma, _ in gold:
        seen[form][lemma] += 1
    prior = Counter()
    for w, r in parsed.items():
        lemmas = {x[0] for x in r}
        if len(lemmas) == 1:
            prior[next(iter(lemmas))] += freq[w]
    out = {}
    for w, r in parsed.items():
        lemmas = sorted({x[0] for x in r}, key=lambda l: (-seen[w][l] if w in seen else 0, -prior[l]))
        if len(lemmas) > 1:
            votes = seen.get(w, Counter())
            if votes[lemmas[0]] > 4 * sum(votes[l] for l in lemmas[1:]) or (
                    not votes and prior[lemmas[0]] > 10 * prior[lemmas[1]]):
                lemmas = lemmas[:1]
        out[w] = [x for x in sorted(r) if x[0] in lemmas]
    return out


class Audit:
    def __init__(self, sbl, data, corpus):
        self.freq = freq = data[corpus]
        readings = resolve(data["readings"], data["wiki"], data["gold"])
        self.lemmas = {w: {x[0] for x in r} for w, r in readings.items()}
        pos = defaultdict(set)
        for r in readings.values():
            for lemma, p, _ in r:
                pos[lemma].add(p)
        words = sorted(set(readings) | set(pos))
        self.stem = stem = ev.snowball_map(ev.build(sbl), words)

        nominal = [w for w, r in readings.items() if freq[w] and len(self.lemmas[w]) == 1
                   and all(p in NOMINAL and not KEPT.search(t) for _, p, t in r)]
        forms = defaultdict(Counter)
        for w in nominal:
            forms[next(iter(self.lemmas[w]))][stem[w]] += freq[w]
        self.usual = {l: c.most_common(1)[0][0] for l, c in forms.items()}
        self.split = {w: freq[w] for w in nominal if stem[w] != self.usual[next(iter(self.lemmas[w]))]}

        groups = defaultdict(Counter)
        for w, r in readings.items():
            if freq[w] and len(self.lemmas[w]) == 1 and r[0][1] in NOUNS | VERBS:
                groups[stem[w]][r[0][0]] += freq[w]
        self.merged, self.with_ = Counter(), {}
        for s, c in groups.items():
            # The word that the stem spells out is intact.  The others were cut down to it.
            owner = s if s in c else c.most_common(1)[0][0]
            for l, n in c.most_common():
                if l != owner and not related(l, owner, pos):
                    self.merged[l] += min(n, c[owner])
                    self.with_.setdefault(l, (s, owner))

        self.unclear = {w: freq[w] for w, s in self.lemmas.items() if freq[w] and len(s) > 1
                        and len({stem[l] for l in s}) > 1}
        self.n_nominal = sum(freq[w] for w in nominal)
        self.n_all = sum(freq[w] for w in readings)

    def rates(self):
        return {"split": 100 * sum(self.split.values()) / self.n_nominal,
                "merged": 100 * sum(self.merged.values()) / self.n_all}

    def by_word(self):
        cost = Counter(self.merged)
        for w, n in self.split.items():
            cost[next(iter(self.lemmas[w]))] += n
        return cost

    def patterns(self):
        words, roots, example = Counter(), defaultdict(set), defaultdict(list)
        for w, n in self.split.items():
            l = next(iter(self.lemmas[w]))
            a, b = self.stem[w], self.usual[l]
            k = len(os.path.commonprefix([a, b]))
            key = (a[k:] or "nothing", b[k:] or "nothing")
            words[key] += n
            roots[key].add(l)
            example[key].append((n, f"{w} -> {a}, not {b}"))
        return [(n, len(roots[k]), k, [e for _, e in sorted(example[k], reverse=True)[:4]])
                for k, n in words.most_common()]


def treebank(audit_stem_binary, gold):
    m = ev.snowball_map(audit_stem_binary, sorted({x for a, b, _ in gold for x in (a, b)}))
    nouns = [(a, b) for a, b, p in gold if p in ("NOUN", "PROPN", "ADJ", "ADV", "NUM")]
    return len(nouns), 100 * sum(m[a] == m[b] for a, b in nouns) / len(nouns)


def report(args, data):
    for corpus in ("wiki", "news"):
        a = Audit(args.sbl, data, corpus)
        r = a.rates()
        print(f"{corpus}: {r['split']:.2f}% of nouns and adjectives split, {r['merged']:.2f}% of words merged")
        if corpus == "wiki":
            wiki = a
    n, ok = treebank(ev.build(args.sbl), data["gold"])
    print(f"treebank: {ok:.1f}% of {n} nouns get the stem of their dictionary form")
    cost = wiki.by_word()
    rank = {l: i for i, l in enumerate((l for l, _ in cost.most_common()), 1)}
    if args.words:
        for w in args.words.split():
            for l in sorted(wiki.lemmas.get(w, ())) or ["?"]:
                print(f"  {w} -> {wiki.stem.get(w, '?')}, from {l}, rank {rank.get(l)}, {cost[l]} words")
        return
    print(f"\n{len(cost)} dictionary words with a mistake, most frequent first")
    for l, n in cost.most_common(args.top):
        s, other = wiki.with_.get(l, ("", ""))
        bad = max((w for w in wiki.split if l in wiki.lemmas[w]), key=wiki.freq.get, default=None)
        why = [f"gets {s}, the stem of {other}"] if s else []
        why += [f"{bad} -> {wiki.stem[bad]}, usually {wiki.usual[l]}"] if bad else []
        print(f"  {n:7d}  {l}: {'; '.join(why)}")
    unclear = Counter(wiki.unclear)
    print(f"\n{len(unclear)} forms ({100 * sum(unclear.values()) / wiki.n_all:.1f}% of words) have two readings; a person has to say which is usual")
    for w, n in unclear.most_common(args.top // 2):
        print(f"  {n:7d}  {w} -> {wiki.stem[w]}: could be {' or '.join(sorted(wiki.lemmas[w]))}")
    print("\nsplit patterns shared by many words, which may be a rule")
    for n, roots, (got, want), ex in [p for p in wiki.patterns() if p[1] >= 20][:args.top // 2]:
        print(f"  {n:7d}  {roots:4d} words  ends in {got} instead of {want}: {'; '.join(ex)}")


def gate(args, data):
    """Fail when a change makes the total worse, and name the words that got worse."""
    failed = False
    for corpus in ("wiki", "news"):
        new, old = Audit(args.sbl, data, corpus), Audit(args.against, data, corpus)
        for k, v in new.rates().items():
            before = old.rates()[k]
            worse = v > before + 0.005
            failed |= worse
            print(f"{corpus} {k}: {before:.3f}% -> {v:.3f}%{'  WORSE' if worse else ''}")
        diff = new.by_word()
        diff.subtract(old.by_word())
        print("  worse:", ", ".join(f"{l} +{n}" for l, n in diff.most_common(args.top) if n > 0) or "none")
    sys.exit(1 if failed else 0)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("command", choices=("report", "gate"))
    ap.add_argument("--sbl", default=os.path.join(HERE, "kazakh.sbl"))
    ap.add_argument("--against", default=os.path.join(HERE, "kazakh.sbl"), help="the version to compare with (gate)")
    ap.add_argument("--words", help="show only these words (report)")
    ap.add_argument("--top", type=int, default=40)
    ap.add_argument("--snowball-dir", help="a built Snowball checkout; default .cache/snowball")
    args = ap.parse_args()
    if args.snowball_dir:
        ev.SNOWBALL_DIR = args.snowball_dir
    {"report": report, "gate": gate}[args.command](args, load())


if __name__ == "__main__":
    main()
