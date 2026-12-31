#!/usr/bin/env python3
"""Load Kazakh Wikipedia into PostgreSQL twice: with ordinary search and with pg_kazsearch.

Both sides get the same tables, indexes and ranking.  Only the text search
configuration differs: `simple`, which is what PostgreSQL offers for Kazakh
without an extension, against `kazakh_cfg` with Russian-keyboard restoration.

    just hybrid-up
    uv run --no-project --with "psycopg[binary]" python demo/load.py

The articles are the KazQAD passages in .cache/kazqad (`just eval-kazqad`
downloads them).  The text is from Kazakh Wikipedia, CC BY-SA.
"""
import argparse
import glob
import gzip
import html
import json
import os
import re

import psycopg

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SERVER = "postgresql://postgres:postgres@localhost:55439/"

# Chosen on the KazQAD train and validation questions; see demo/score.py.
TITLE_WEIGHT = 14

PASSAGES = """
CREATE TABLE passages (
    id      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    docid   text NOT NULL,
    page_id int  NOT NULL,
    title   text NOT NULL,
    body    text NOT NULL
)
"""

KEYBOARD_CONFIG = """
CREATE TEXT SEARCH DICTIONARY kazakh_kb_dict (
    TEMPLATE = pg_kazsearch_template, lexicon = kaz_stems, keyboard = restore
);
CREATE TEXT SEARCH CONFIGURATION kazakh_kb_cfg (COPY = kazakh_cfg);
ALTER TEXT SEARCH CONFIGURATION kazakh_kb_cfg
    ALTER MAPPING REPLACE pg_kazsearch_dict WITH kazakh_kb_dict;
"""

# pg_textsearch cannot choose between two BM25 indexes on one column, so each
# side has its own schema.
SIDE = """
CREATE SCHEMA {side};

CREATE TABLE {side}.passages AS
    SELECT id, docid, page_id, title, body, title || E'\\n' || body AS doc,
           to_tsvector('{cfg}', title) AS title_terms
    FROM public.passages;
ALTER TABLE {side}.passages ADD PRIMARY KEY (id);
CREATE INDEX passages_{side}_bm25 ON {side}.passages
    USING bm25 (doc) WITH (text_config = '{cfg}', b = 0.3);

CREATE TABLE {side}.pages AS
    SELECT page_id, title, min(id) AS first_id FROM public.passages GROUP BY 1, 2;
CREATE INDEX pages_{side}_bm25 ON {side}.pages
    USING bm25 (title) WITH (text_config = '{cfg}');

-- 100 passages by text and 30 pages by title, reordered by BM25 plus how much
-- of the title and of the query match each other.  Selecting `doc <@> query`, or
-- moving the BM25 scan into a WITH clause, stems all 100 passages again.
CREATE FUNCTION {side}.search(query text, max_results int DEFAULT 10)
RETURNS TABLE (id bigint, docid text, page_id int, title text, body text, score float8)
LANGUAGE plpgsql STABLE AS $$
BEGIN
    RETURN QUERY EXECUTE format($q$
        SELECT p.id, p.docid, p.page_id, p.title, p.body,
               c.bm25 + {weight} * coalesce(
                   power((SELECT count(*) FROM unnest(tsvector_to_array(p.title_terms)) t
                          WHERE t = ANY (q.terms)), 2)
                   / nullif(length(p.title_terms) * cardinality(q.terms), 0), 0)
        FROM (
            SELECT u.id, max(u.bm25) AS bm25 FROM (
                (SELECT p.id, -bm25_get_current_score() AS bm25
                 FROM {side}.passages p
                 ORDER BY p.doc <@> to_bm25query(%1$L, '{side}.passages_{side}_bm25')
                 LIMIT 100)
                UNION ALL
                (SELECT p.first_id, 0
                 FROM {side}.pages p
                 ORDER BY p.title <@> to_bm25query(%1$L, '{side}.pages_{side}_bm25')
                 LIMIT 30)
            ) u GROUP BY u.id
        ) c
        JOIN {side}.passages p USING (id),
        (SELECT tsvector_to_array(to_tsvector('{cfg}', %1$L)) AS terms) q
        ORDER BY 6 DESC, 1
        LIMIT %2$s
    $q$, query, max_results);
END $$;
"""


def clean(text):
    """Drop what the Wikipedia export left behind: tags, entities, table styles, == headings ==."""
    text = html.unescape(html.unescape(text)).replace("\0", "")
    text = re.sub(r"<!--.*?-->|</?[a-zA-Z][^<>]*>", " ", text, flags=re.S)
    text = re.sub(r"\{\||\|\}|\b[a-z]+ ?= ?\"[^\"\n]*\"", " ", text)
    return re.sub(r"={2,}", " ", text).strip()


def passages():
    paths = sorted(glob.glob(os.path.join(ROOT, ".cache", "kazqad", "corpus", "*.gz")))
    if not paths:
        raise SystemExit("no articles in .cache/kazqad; run `just eval-kazqad` first")
    for path in paths:
        with gzip.open(path, "rt", encoding="utf-8") as f:
            for line in f:
                d = json.loads(line)
                body = clean(d["text"])
                # Table leftovers such as "|}" are not text.
                if len(re.findall(r"[^\W\d_]{2,}", body)) >= 5:
                    yield d["docid"], int(d["docid"].split("_")[0]), d["title"], body


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--server", default=SERVER)
    ap.add_argument("--db", default="kazwiki_demo", help="a new database; the script stops if it exists")
    args = ap.parse_args()
    with psycopg.connect(args.server + "postgres", autocommit=True) as conn:
        conn.execute(f'CREATE DATABASE "{args.db}"')
    with psycopg.connect(args.server + args.db, autocommit=True) as conn:
        conn.execute("SET maintenance_work_mem = '1GB'")
        conn.execute("CREATE EXTENSION pg_kazsearch; CREATE EXTENSION pg_textsearch")
        conn.execute(KEYBOARD_CONFIG)
        conn.execute(PASSAGES)
        with conn.cursor().copy("COPY passages (docid, page_id, title, body) FROM STDIN") as copy:
            for row in passages():
                copy.write_row(row)
        for side, cfg in (("plain", "pg_catalog.simple"), ("kazakh", "public.kazakh_kb_cfg")):
            conn.execute(SIDE.format(side=side, cfg=cfg, weight=TITLE_WEIGHT))
        conn.execute("VACUUM ANALYZE")
        n, pages = conn.execute("SELECT count(*), count(DISTINCT page_id) FROM passages").fetchone()
        print(f"{args.db}: {n:,} passages from {pages:,} articles")


if __name__ == "__main__":
    main()
