# Kazakh Wikipedia search demo

One query, two result lists from the same PostgreSQL. The left list is ordinary search with the `simple` configuration. The right list uses pg_kazsearch. Both have the same tables, indexes and ranking, so the extension is the only difference.

```bash
just hybrid-up     # PostgreSQL 18 with pg_kazsearch and pg_textsearch, on localhost:55439
just eval-kazqad   # once, downloads the articles
just demo-load     # loads 233,325 articles, about 4 minutes
just demo          # http://localhost:3000
```

`load.py` creates the database, and its `search` function holds the ranking: BM25 over passages, plus a bonus when the title matches the query. `web/` is the page, in Next.js. Set `DATABASE_URL` to use another server.

`just demo-score` runs the 1,929 KazQAD test questions through both `search` functions and writes `eval/results/demo.json`:

| | nDCG@10 |
| --- | --- |
| Ordinary search | 0.237 |
| pg_kazsearch | 0.318 |
| Difference (95% CI) | +0.081 [+0.068, +0.094] |

The weight of the title bonus was chosen on the train and validation questions, with pg_kazsearch only. The ordinary side uses the same weight.

The texts are from Kazakh Wikipedia, CC BY-SA, as packaged by [KazQAD](https://github.com/IS2AI/KazQAD).
