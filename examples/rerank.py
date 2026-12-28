#!/usr/bin/env python3
"""Kazakh search with re-ranking: BM25 in PostgreSQL, then a cross-encoder.

Uses the `docs` table and the BM25 index from examples/hybrid-search.sql.  The
embedding column is not needed.

    pip install "psycopg[binary]" sentence-transformers
    python examples/rerank.py --dsn postgresql://localhost/mydb "мал шаруашылығын дамыту"

The model (BAAI/bge-reranker-v2-m3, about 2 GB) downloads on the first run and
needs a GPU or an Apple Silicon Mac to answer in about a second.
"""
import argparse

import psycopg
from sentence_transformers import CrossEncoder

CANDIDATES = """
    SELECT title, body FROM docs
    ORDER BY doc <@> to_bm25query(%s, 'docs_bm25_idx')
    LIMIT %s
"""


def search(conn, model, query, limit=10, depth=50):
    """The best `limit` of the `depth` documents that BM25 finds, as (score, title)."""
    docs = conn.execute(CANDIDATES, (query, depth)).fetchall()
    if not docs:
        return []
    scores = model.predict([(query, f"{title}. {body}") for title, body in docs])
    return sorted(((float(s), title) for s, (title, _) in zip(scores, docs)), reverse=True)[:limit]


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("query")
    ap.add_argument("--dsn", required=True)
    ap.add_argument("--depth", type=int, default=50, help="how many BM25 results to re-rank")
    args = ap.parse_args()
    reranker = CrossEncoder("BAAI/bge-reranker-v2-m3", max_length=512)
    with psycopg.connect(args.dsn) as connection:
        for score, title in search(connection, reranker, args.query, depth=args.depth):
            print(f"{score:.3f}  {title}")
