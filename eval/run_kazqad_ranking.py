#!/usr/bin/env python3
"""What improves Kazakh search once the stemmer is fixed?  Two changes, measured on KazQAD.

  length   BM25's length normalisation b.  pg_textsearch uses 0.75 by default.
           The news queries (gold_v2) are a check on normal-length articles.
  rerank   a cross-encoder reorders the top passages that BM25 returns

The passages, questions, tokenizer and stopwords are those of eval/run_kazqad.py.
Re-ranking starts from the same BM25 run as the main KazQAD table (k1=0.9, b=0.4).
Its scores are cached in .cache/kazqad, so an interrupted run continues.

    just eval-ranking
"""
import argparse
import hashlib
import json
import os
import pickle
import sys
import time
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run_kazqad as K  # noqa: E402

MODEL = "BAAI/bge-reranker-v2-m3"
REVISION = "953dc6f6f85a1b2dbfca4c34a2796e7dde08d41e"
MAX_TOKENS = 512
SYSTEMS = ("no stemming", "rust+lexicon")
DEFAULT_K1, DEFAULT_B, LOW_B = 1.2, 0.75, 0.3
B_VALUES = (DEFAULT_B, 0.4, LOW_B, 0.2, 0.1, 0.0)


class Index:
    def __init__(self, system, raw, stop):
        self.raw, self.stop = raw, stop
        m, self.stem_of, _ = K.stem_matrix(K.stem_vocab(system, list(raw.vocab), None))
        self.bm25 = K.Bm25((raw.counts @ m).tocsr(), raw.doc_len)

    def run(self, texts, k1, b, depth=K.TOP_K):
        weights = self.bm25.weights(k1, b)
        for text in texts:
            terms = {int(self.stem_of[self.raw.vocab[t]]) for t in K.tokenize(text, "alnum")
                     if t in self.raw.vocab and t not in self.stop}
            yield self.bm25.search(weights, sorted(t for t in terms if self.bm25.df[t] > 0), depth)[0]


def metrics(rankings, split, docid_index):
    return np.array([K.query_metrics(r, {docid_index[d] for d in rel if d in docid_index}, len(rel))[:4]
                     for r, rel in zip(rankings, split.relevant)])


def paired(a, b):
    n = len(a)
    idx = np.random.default_rng(13).integers(0, n, (10000, n))
    delta, lo, hi = K.paired_bootstrap(a - b, idx)
    return {"delta": delta, "ci95": [lo, hi]}


def length_part(indexes, raw, splits, docid_index):
    lengths = raw.doc_len
    out = {"k1": DEFAULT_K1, "splits": {},
           "passage_tokens": dict(zip(("p10", "median", "p90"), np.percentile(lengths, (10, 50, 90)).tolist()))}
    for s in splits:
        relevant = [lengths[docid_index[d]] for rel in s.relevant for d in rel if d in docid_index]
        block = {"questions": len(s.qids), "relevant_passage_tokens_median": float(np.median(relevant)), "systems": {}}
        for system, index in indexes.items():
            rows, per_question = {}, {}
            for b in B_VALUES:
                rankings = list(index.run(s.texts, DEFAULT_K1, b))
                per_question[b] = metrics(rankings, s, docid_index)
                top = np.concatenate([lengths[r[:10]] for r in rankings])
                rows[str(b)] = {**K.mean_row(per_question[b]), "top10_tokens_median": float(np.median(top))}
                print(f"  {s.name} {system} b={b}: nDCG@10 {rows[str(b)]['ndcg@10']:.3f}, "
                      f"median top-10 length {np.median(top):.0f}", flush=True)
            block["systems"][system] = {"by_b": rows, f"ndcg@10_b{LOW_B}_minus_b{DEFAULT_B}":
                                        paired(per_question[LOW_B][:, 0], per_question[DEFAULT_B][:, 0])}
        out["splits"][s.name] = block

    ev = K.eval_snowball
    docs, queries, doc_toks, q_toks = ev.load_gold()
    stems = ev.rust_map(sorted({t for ts in doc_toks + q_toks for t in ts}), lexicon=True)
    low, default = (ev.bm25_per_query(stems, docs, queries, doc_toks, q_toks, k1=DEFAULT_K1, b=b)
                    for b in (LOW_B, DEFAULT_B))
    out["gold_v2"] = {"queries": len(queries), "article_tokens_median": float(np.median([len(d) for d in doc_toks]))}
    for name, i in (("recall@10", 0), ("mrr@10", 1)):
        delta, lo, hi = ev.bootstrap_ci(low[i], default[i])
        out["gold_v2"][name] = {str(LOW_B): ev.mean(low[i]), str(DEFAULT_B): ev.mean(default[i]),
                                "difference": {"delta": delta, "ci95": [lo, hi]}}
    print("  gold_v2", json.dumps(out["gold_v2"]), flush=True)
    return out


def score_pairs(pairs, texts, questions):
    """Cross-encoder score of every (question id, passage id) pair, resumable."""
    import torch
    from transformers import AutoModelForSequenceClassification, AutoTokenizer

    tag = hashlib.sha1(f"{MODEL}{REVISION}{MAX_TOKENS}".encode()).hexdigest()[:10]
    path = K.CACHE / f"rerank-{tag}.pkl"
    scores = pickle.loads(path.read_bytes()) if path.exists() else {}
    todo = sorted((p for p in pairs if p not in scores), key=lambda p: len(texts[p[1]]))
    device = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"
    if not todo:
        return scores, device, None
    tokenizer = AutoTokenizer.from_pretrained(MODEL, revision=REVISION)
    model = AutoModelForSequenceClassification.from_pretrained(
        MODEL, revision=REVISION, dtype=torch.float32 if device == "cpu" else torch.float16).to(device).eval()

    def save():
        path.with_suffix(".tmp").write_bytes(pickle.dumps(scores))
        os.replace(path.with_suffix(".tmp"), path)

    start = time.perf_counter()
    with torch.no_grad():
        for i in range(0, len(todo), 32):
            batch = todo[i:i + 32]
            x = tokenizer([questions[q] for q, _ in batch], [texts[d] for _, d in batch], padding=True,
                          truncation=True, max_length=MAX_TOKENS, return_tensors="pt").to(device)
            for pair, s in zip(batch, model(**x).logits.view(-1).float().cpu().tolist()):
                scores[pair] = s
            if i // 32 % 300 == 299:
                save()
                print(f"  scored {i + 32} of {len(todo)} pairs, {time.perf_counter() - start:.0f}s", flush=True)
    seconds = time.perf_counter() - start
    save()
    return scores, device, seconds / len(todo)


def rerank_part(indexes, raw, split, docid_index, depth):
    k1, b = K.PARAM_SETS[K.PRIMARY_PARAMS]
    first = {name: list(index.run(split.texts, k1, b)) for name, index in indexes.items()}
    questions = dict(zip(split.qids, split.texts))
    pairs = {(q, raw.docids[i]) for runs in first.values() for q, r in zip(split.qids, runs) for i in r[:depth]}
    needed = {d for _, d in pairs}
    texts = {d: f"{title}. {text}" for d, title, text in K.iter_passages() if d in needed}
    print(f"  {len(pairs)} question-passage pairs", flush=True)
    scores, device, seconds = score_pairs(pairs, texts, questions)

    out = {"model": MODEL, "revision": REVISION, "depth": depth, "first_stage": K.PRIMARY_PARAMS,
           "questions": len(split.qids), "device": device, "seconds_per_pair": seconds, "systems": {}}
    per_question = {}
    for name, runs in first.items():
        reordered = [np.concatenate([np.array(sorted(r[:depth], key=lambda i: -scores[q, raw.docids[i]]), dtype=int),
                                     r[depth:]]) for q, r in zip(split.qids, runs)]
        before, after = metrics(runs, split, docid_index), metrics(reordered, split, docid_index)
        per_question[name] = after[:, 0]
        in_reach = np.mean([bool({raw.docids[i] for i in r[:depth]} & set(rel)) for r, rel in zip(runs, split.relevant)])
        out["systems"][name] = {"bm25": K.mean_row(before), "reranked": K.mean_row(after),
                                "ndcg@10_reranked_minus_bm25": paired(after[:, 0], before[:, 0]),
                                "questions_with_relevant_passage_in_depth": float(in_reach)}
        print(f"  {name}: nDCG@10 {before[:, 0].mean():.3f} -> {after[:, 0].mean():.3f}, "
              f"a relevant passage in the top {depth} for {in_reach:.1%}", flush=True)
    out["ndcg@10_stemming_minus_none_after_reranking"] = paired(per_question[SYSTEMS[1]], per_question[SYSTEMS[0]])
    print("  stemming - none, both re-ranked:", out["ndcg@10_stemming_minus_none_after_reranking"], flush=True)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--part", choices=("length", "rerank"), action="append", help="default: both")
    ap.add_argument("--depth", type=int, default=50, help="how many BM25 results to re-rank")
    ap.add_argument("--out", default=str(K.ROOT / "eval" / "results" / "kazqad_ranking.json"))
    args = ap.parse_args()
    parts = args.part or ["length", "rerank"]

    K.fetch_dataset()
    stop = {w.strip() for w in open(K.STOPWORDS, encoding="utf-8") if w.strip()}
    questions = [t for s in K.SPLITS for t in K.read_topics(s).values()]
    raw = K.build_raw_index(K.PRIMARY, stop, questions, set(), 0)
    docid_index = {d: i for i, d in enumerate(raw.docids)}
    splits = [K.load_split(s, docid_index) for s in K.SPLITS]
    indexes = {name: Index(name, raw, stop) for name in SYSTEMS}

    out = Path(args.out)
    result = json.loads(out.read_text(encoding="utf-8")) if out.exists() else {}
    if "length" in parts:
        result["length"] = length_part(indexes, raw, splits, docid_index)
    if "rerank" in parts:
        result["rerank"] = rerank_part(indexes, raw, splits[0], docid_index, args.depth)
    out.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
