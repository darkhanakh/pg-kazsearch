#!/usr/bin/env python3
"""Measure kazakh_search() inside PostgreSQL.

    just hybrid-up
    uv run --no-project --with "psycopg[binary]" --with numpy python eval/measure_kazakh_search.py

Two tables that need different settings when they are tuned by hand:

  news    2,999 whole articles and the 132 gold_v2 queries, typed properly and on
          a Russian keyboard, against the tsvector query of the README quickstart
  wiki    760k KazQAD passages of very uneven length and the 1,929 test questions

The title bonus in kazakh_search() was chosen on the KazQAD train and validation
questions.  Nothing was chosen on the news queries.  Needs the files that
`just scrape` and `just eval-kazqad` download, and creates a scratch database.
"""
import argparse
import json
import os
import sys
import time

import numpy as np
import psycopg

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "demo"))
from load import SERVER, passages  # noqa: E402
from score import ndcg, questions  # noqa: E402

DB = "kazakh_search_eval"

QUICKSTART = """
    SELECT url FROM news, websearch_to_tsquery('kazakh_cfg', %s) q
    WHERE fts @@ q ORDER BY ts_rank_cd(fts, q) DESC LIMIT 10
"""


def read_jsonl(path):
    with open(os.path.join(ROOT, path), encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def run(conn, sql, queries):
    rows, ms = [], []
    for q in queries:
        t = time.perf_counter()
        rows.append([r[0] for r in conn.execute(sql, (q,))])
        ms.append(1000 * (time.perf_counter() - t))
    return rows, {"ms_p50": round(np.percentile(ms, 50), 1), "ms_p95": round(np.percentile(ms, 95), 1)}


def difference(a, b):
    d = np.array(a) - np.array(b)
    rng = np.random.default_rng(0)
    means = [rng.choice(d, len(d)).mean() for _ in range(10_000)]
    return {"mean": round(d.mean(), 4), "ci95": [round(x, 4) for x in np.percentile(means, [2.5, 97.5])]}


def news(conn):
    conn.execute("""
        CREATE TABLE news (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, url text, title text, body text,
            fts tsvector GENERATED ALWAYS AS (setweight(to_tsvector('kazakh_cfg', title), 'A') ||
                                              setweight(to_tsvector('kazakh_cfg', body), 'B')) STORED)""")
    with conn.cursor().copy("COPY news (url, title, body) FROM STDIN") as copy:
        for d in read_jsonl("data/corpus/articles.jsonl"):
            copy.write_row((d["url"], d["title"], d["body"]))
    conn.execute("CREATE INDEX ON news USING gin (fts)")
    conn.execute("SELECT kazakh_search_index('news', body => 'body', title => 'title')")
    conn.execute("ANALYZE news")
    out = {}
    for typed, path in (("properly", "eval/gold_queries_v2.jsonl"),
                        ("russian_keyboard", "eval/gold_queries_v2.kbfold.jsonl")):
        gold = read_jsonl(path)
        recall = {}
        out[typed] = {"queries": len(gold)}
        for name, sql in (("quickstart", QUICKSTART),
                          ("kazakh_search", "SELECT url FROM kazakh_search(NULL::news, %s)")):
            found, speed = run(conn, sql, [q["query"] for q in gold])
            recall[name], mrr = [], []
            for q, urls in zip(gold, found):
                relevant = set(q["relevant_urls"])
                hits = [i for i, u in enumerate(urls) if u in relevant]
                recall[name].append(len(hits) / len(relevant))
                mrr.append(1 / (hits[0] + 1) if hits else 0)
            out[typed][name] = {"recall@10": round(np.mean(recall[name]), 4), "mrr@10": round(np.mean(mrr), 4), **speed}
        out[typed]["recall_difference"] = difference(recall["kazakh_search"], recall["quickstart"])
    return out


def wiki(conn):
    conn.execute("CREATE TABLE wiki (docid text, title text, body text)")
    with conn.cursor().copy("COPY wiki FROM STDIN") as copy:
        for docid, _, title, body in passages():
            copy.write_row((docid, title, body))
    t = time.perf_counter()
    conn.execute("SELECT kazakh_search_index('wiki', body => 'body', title => 'title')")
    setup = time.perf_counter() - t
    conn.execute("ANALYZE wiki")
    items = questions("test")
    sql = "SELECT docid FROM kazakh_search(NULL::wiki, %s)"
    run(conn, sql, [q for q, _ in items[:200]])  # warm the cache
    found, speed = run(conn, sql, [q for q, _ in items])
    return {"rows": conn.execute("SELECT count(*) FROM wiki").fetchone()[0], "setup_seconds": round(setup),
            "questions": len(items),
            "ndcg@10": round(np.mean([ndcg(ids, relevant) for ids, (_, relevant) in zip(found, items)]), 4), **speed}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--server", default=SERVER)
    ap.add_argument("--out", default=os.path.join(ROOT, "eval", "results", "kazakh_search.json"))
    args = ap.parse_args()
    os.chdir(ROOT)
    with psycopg.connect(args.server + "postgres", autocommit=True) as admin:
        admin.execute(f"DROP DATABASE IF EXISTS {DB}")
        admin.execute(f"CREATE DATABASE {DB}")
        try:
            with psycopg.connect(args.server + DB, autocommit=True) as conn:
                conn.execute("CREATE EXTENSION pg_kazsearch; CREATE EXTENSION pg_textsearch")
                conn.execute("SET maintenance_work_mem = '1GB'")
                result = {"news": news(conn), "wiki": wiki(conn)}
        finally:
            admin.execute(f"DROP DATABASE {DB}")
    print(json.dumps(result, indent=2))
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()
