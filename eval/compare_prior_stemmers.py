#!/usr/bin/env python3
"""Compare this project with other open-source Kazakh stemmers, on KazQAD.

Same passages, questions, tokenizer, stopwords and BM25 as eval/run_kazqad.py.
Only the stemmer changes.  The other options are

  PHP, 2015            iborodikhin/stemmer-kaz, a list of endings
  Elasticsearch, 2018  gm-soft/Kazakh-Stemmer-Elasticsearch-Plugin, a list of endings
  Hunspell             taem/hunspell-kk, loaded into PostgreSQL with the ispell
                       template, as advised on pgsql-bugs in 2015
  kazakh-stop-eval     iskander-akhmetov/kazakh-stop-eval (2026), the rule-based
                       baseline of a paper on Kazakh library collections

kazakh-stop-eval is a Python file and runs as published.  The two lists are downloaded at a pinned commit and applied by a Python port of
the original loop.  The port has to pass the test cases of the original project
before anything is measured.  Hunspell runs inside a temporary PostgreSQL.  It
returns several lexemes for some words (адам gives ада and адам).  Indexing all
of them counts those words more than once and scores below no stemming, so the
main row keeps the shortest lexeme and the other row is reported next to it.

    just eval-prior
"""
import argparse
import importlib.util
import json
import re
import shutil
import sys
import tempfile
import urllib.request
from pathlib import Path

import numpy as np
import scipy.sparse as sp

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run_kazqad as K  # noqa: E402

CACHE = K.ROOT / ".cache" / "prior_stemmers"
RAW = "https://raw.githubusercontent.com/"
SOURCES = {
    "Stemmer.php": (
        RAW + "iborodikhin/stemmer-kaz/70a123381bd1ddc04bb283cf0e6f1f927af50cb6/src/Stemmer.php",
        "713ee07d6a18512f7744ea17723cfb0d30eaab60ba8e7da2b6c7106ba95570ec"),
    "KazakhStemmerTokenFilter.java": (
        RAW + "gm-soft/Kazakh-Stemmer-Elasticsearch-Plugin/cd32dc031013ab9554e720d8875e1df16eae7e5c"
        "/src/main/java/org/elasticsearch/plugin/KazakhStemmerTokenFilter.java",
        "c88159428d16863892c1ebcd8ee6662d31c1c604fbe14ff38168d6732666fb1b"),
    "kk_KZ.aff": (
        RAW + "taem/hunspell-kk/86f6eeaa0aea4b41044a191ee5ae6311770d9adb/kk_KZ.aff",
        "254293c1c6ae893b87ec5c1fea3b72f696fe7821a3d87740ebad86b780d6e33a"),
    "kk_KZ.dic": (
        RAW + "taem/hunspell-kk/86f6eeaa0aea4b41044a191ee5ae6311770d9adb/kk_KZ.dic",
        "80090f69c0d098425020ab378084d05ec7a4a90155750faf73742cdde7088012"),
    "kazakh_stemmer.py": (
        RAW + "iskander-akhmetov/kazakh-stop-eval/c0657d93996f610ff82644b946fa1dac4794f62f"
        "/scripts/kazakh_stemmer.py",
        "1e4b350dbaba15c9ed4e886029284e93792b32b11fc406f2363fba2309b16032"),
}
PHP, ES, HUNSPELL = "PHP stemmer, 2015", "Elasticsearch plugin, 2018", "Hunspell in PostgreSQL"
STOP_EVAL = "kazakh-stop-eval, 2026"
HUNSPELL_ALL = "Hunspell, every lexeme indexed"
OURS = {"snowball": "Snowball kazakh.sbl", "rust+lexicon": "pg_kazsearch"}
OTHERS = (HUNSPELL, PHP, ES, STOP_EVAL)
ORDER = ("no stemming", *OTHERS, HUNSPELL_ALL, *OURS.values())
VOWELS = set("аәоөұүыіеиуёэюя")
# Both lists spell some endings with the Latin letters i and c, which never match Kazakh text.
CYRILLIC = str.maketrans("ic", "іс")


def fetch():
    CACHE.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in SOURCES.items():
        path = CACHE / name
        if not path.exists():
            urllib.request.urlretrieve(url, path)
        if K.sha256(path) != digest:
            sys.exit(f"SHA-256 mismatch for {path}; delete it to download again")


def php_stemmer(endings):
    """Remove each ending once, longest first, and repeat until nothing changes."""
    endings = sorted(endings, key=len, reverse=True)

    def stem(word):
        while True:
            before = word
            for e in endings:
                if word.endswith(e):
                    word = word[:-len(e)]
            if word == before or not word:
                return word
    return stem


def es_stemmer(endings):
    """Remove the first ending in the list that matches, while two vowels are left."""
    def stem(word):
        while len(word) > 2 and sum(c in VOWELS for c in word) >= 2:
            e = next((e for e in endings if word.endswith(e)), None)
            if e is None:
                break
            word = word[:-len(e)]
        return word
    return stem


def list_stemmers():
    php = (CACHE / "Stemmer.php").read_text(encoding="utf-8")
    php = re.findall(r"'([^']+)'", re.search(r"\$suffixes = \[(.*?)\];", php, re.S)[1])
    java = (CACHE / "KazakhStemmerTokenFilter.java").read_text(encoding="utf-8")
    java = re.search(r"suffixes\[\] = \{(.*?)\};", java, re.S)[1]
    java = [e for line in java.splitlines() if not line.strip().startswith("//")
            for e in re.findall(r'"([^"]+)"', line)]

    # The test cases of the two projects, on their lists as published.
    for stem, cases in (
        (php_stemmer(php), {"адамға": "адам", "мұғалiмiмiзге": "мұғалiмi"}),
        (es_stemmer(java), {"словобын": "слово", "словобынңіздер": "слово", "құқықтары": "құқық",
                            "жасаулары": "жас", "келеді": "ке", "құралдарын": "құрал",
                            "мерзімдерден": "мерзім", "тумысышалықбен": "тум", "интернет": "интернет",
                            "сіздер": "сіз", "сл": "сл", "нгднк": "нгднк"}),
    ):
        for word, expected in cases.items():
            assert stem(word) == expected, (word, stem(word), expected)
    return {PHP: php_stemmer([e.translate(CYRILLIC) for e in php]),
            ES: es_stemmer([e.translate(CYRILLIC) for e in java])}


def stop_eval_stemmer():
    spec = importlib.util.spec_from_file_location("kazakh_stemmer", CACHE / "kazakh_stemmer.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    # Its stem_text() replaces ё before it stems a word.
    return lambda word: module.stem_word(word.replace("ё", "е"))


def hunspell_lexemes(words):
    """Every lexeme that PostgreSQL's ispell template returns.  An unknown word stays whole."""
    import pgserver
    import psycopg2

    share = Path(pgserver.__file__).parent / "pginstall" / "share" / "postgresql" / "tsearch_data"
    shutil.copy(CACHE / "kk_KZ.aff", share / "kk_kz.affix")
    shutil.copy(CACHE / "kk_KZ.dic", share / "kk_kz.dict")
    with tempfile.TemporaryDirectory(prefix="kkpg") as tmp:
        server = pgserver.get_server(tmp, cleanup_mode="delete")
        try:
            with psycopg2.connect(server.get_uri()) as conn, conn.cursor() as cur:
                cur.execute("CREATE TEXT SEARCH DICTIONARY kazakh_ispell "
                            "(TEMPLATE = ispell, DictFile = kk_kz, AffFile = kk_kz)")
                out = []
                for i in range(0, len(words), 50000):
                    cur.execute("SELECT ts_lexize('kazakh_ispell', w) FROM unnest(%s::text[]) "
                                "WITH ORDINALITY AS t(w, n) ORDER BY n", (words[i:i + 50000],))
                    out += [sorted(set(r[0])) if r[0] else None for r in cur.fetchall()]
        finally:
            server.cleanup()
    return [x or [w] for x, w in zip(out, words)], sum(x is not None for x in out)


def score(terms, raw, stop, splits, docid_index):
    """Per-question metrics when each raw token is indexed under one or more terms."""
    ids = {}
    rows, cols = [], []
    for i, ts in enumerate(terms):
        for t in ts:
            rows.append(i)
            cols.append(ids.setdefault(t, len(ids)))
    m = sp.csr_matrix((np.ones(len(rows)), (rows, cols)), shape=(len(terms), len(ids)))
    bm25 = K.Bm25((raw.counts @ m).tocsr(), raw.doc_len)
    weights = bm25.weights(*K.PARAM_SETS[K.PRIMARY_PARAMS])
    out = {}
    for s in splits:
        per_question = []
        for text, relevant in zip(s.texts, s.relevant):
            tokens = [t for t in K.tokenize(text, "alnum") if t in raw.vocab and t not in stop]
            query = sorted({ids[x] for t in tokens for x in terms[raw.vocab[t]]})
            ranked, _ = bm25.search(weights, [q for q in query if bm25.df[q] > 0])
            rel = {docid_index[d] for d in relevant if d in docid_index}
            per_question.append(K.query_metrics(ranked, rel, len(relevant))[:4])
        out[s.name] = np.array(per_question)
    return out, len(ids)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", default=str(K.ROOT / "eval" / "results" / "prior_stemmers.json"))
    args = ap.parse_args()
    fetch()
    stemmers = list_stemmers() | {STOP_EVAL: stop_eval_stemmer()}
    print("the ports pass the test cases of both projects")
    K.fetch_dataset()
    K.ensure_snowball_compiler()

    stop = {w.strip() for w in open(K.STOPWORDS, encoding="utf-8") if w.strip()}
    questions = [t for s in K.SPLITS for t in K.read_topics(s).values()]
    raw = K.build_raw_index(K.PRIMARY, stop, questions, set(), 0)
    docid_index = {d: i for i, d in enumerate(raw.docids)}
    splits = [K.load_split(s, docid_index) for s in K.SPLITS]
    words = list(raw.vocab)

    binary = K.eval_snowball.build(str(K.SBL))
    hunspell, known = hunspell_lexemes(words)
    systems = {"no stemming": [[w] for w in words], HUNSPELL_ALL: hunspell,
               HUNSPELL: [[min(x, key=len)] for x in hunspell]}
    systems |= {name: [[stem(w) or w] for w in words] for name, stem in stemmers.items()}
    systems |= {label: [[t] for t in K.stem_vocab(key, words, binary)] for key, label in OURS.items()}

    scores, result = {}, {"parameters": K.PRIMARY_PARAMS, "sources": {n: list(v) for n, v in SOURCES.items()},
                          "hunspell_known_share_of_vocabulary": known / len(words), "splits": {}}
    index_terms = {}
    for name in ORDER:
        scores[name], index_terms[name] = score(systems[name], raw, stop, splits, docid_index)
    result["index_terms"] = index_terms
    for s in splits:
        n = len(s.qids)
        idx = np.random.default_rng(13).integers(0, n, (10000, n))
        block = {"questions": n, "metrics": {}, "ndcg@10_difference": {}}
        print(f"\n{s.name}, {n} questions")
        for name in ORDER:
            block["metrics"][name] = K.mean_row(scores[name][s.name])
            print(f"  {name:28s}", "  ".join(f"{m} {v:.3f}" for m, v in block["metrics"][name].items()))
        for ours in OURS.values():
            for other in OTHERS:
                d, lo, hi = K.paired_bootstrap(scores[ours][s.name][:, 0] - scores[other][s.name][:, 0], idx)
                block["ndcg@10_difference"][f"{ours} - {other}"] = {"delta": d, "ci95": [lo, hi]}
                print(f"  {ours} - {other}: {d:+.3f} [{lo:+.3f}, {hi:+.3f}]")
        result["splits"][s.name] = block
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(result, f, ensure_ascii=False, indent=2)
        f.write("\n")
    print(f"\nwrote {args.out}")


if __name__ == "__main__":
    main()
