#!/usr/bin/env python3
"""Score both sides of the demo on the KazQAD questions, inside PostgreSQL.

    uv run --no-project --with "psycopg[binary]" --with numpy python demo/score.py --out eval/results/demo.json
"""
import argparse
import json
import math
import time
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import psycopg

DATA = ".cache/kazqad"
WORKERS = 6


def questions(split):
    with open(f"{DATA}/topics/kazqad-topics-v1.0-kk-{split}.tsv", encoding="utf-8") as f:
        text = dict(line.rstrip("\n").split("\t", 1) for line in f)
    relevant = {}
    with open(f"{DATA}/qrels/kazqad-qrels-v1.0-{split}.tsv", encoding="utf-8") as f:
        for line in f:
            qid, _, docid, grade = line.split()
            if int(grade) > 0:
                relevant.setdefault(qid, set()).add(docid)
    return [(text[q], relevant[q]) for q in text if q in relevant]


def ndcg(docids, relevant, k=10):
    gain = sum(1 / math.log2(i + 2) for i, d in enumerate(docids[:k]) if d in relevant)
    return gain / sum(1 / math.log2(i + 2) for i in range(min(k, len(relevant))))


def run(dsn, side, items):
    out = np.zeros((len(items), 2))

    def work(start):
        with psycopg.connect(dsn) as conn:
            for i in range(start, len(items), WORKERS):
                query, relevant = items[i]
                t = time.perf_counter()
                rows = conn.execute(f"SELECT docid FROM {side}.search(%s, 10)", (query,)).fetchall()
                out[i] = ndcg([r[0] for r in rows], relevant), 1000 * (time.perf_counter() - t)

    with ThreadPoolExecutor(WORKERS) as pool:
        list(pool.map(work, range(WORKERS)))
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--dsn", default="postgresql://postgres:postgres@localhost:55439/kazwiki_demo")
    ap.add_argument("--split", default="test", choices=("train", "validation", "test"))
    ap.add_argument("--out")
    args = ap.parse_args()
    items = questions(args.split)
    result = {"split": args.split, "questions": len(items)}
    scores = {}
    for side in ("plain", "kazakh"):
        run(args.dsn, side, items[:200])  # warm the cache
        r = run(args.dsn, side, items)
        scores[side] = r[:, 0]
        p50, p95 = np.percentile(r[:, 1], [50, 95])
        result[side] = {"ndcg@10": round(r[:, 0].mean(), 4), "ms_p50": round(p50, 1), "ms_p95": round(p95, 1)}
    diff = scores["kazakh"] - scores["plain"]
    rng = np.random.default_rng(0)
    means = [rng.choice(diff, len(diff)).mean() for _ in range(10_000)]
    result["difference"] = {"mean": round(diff.mean(), 4), "ci95": [round(x, 4) for x in np.percentile(means, [2.5, 97.5])]}
    print(json.dumps(result, indent=2))
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=2)
            f.write("\n")


if __name__ == "__main__":
    main()
