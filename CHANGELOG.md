# Changelog

Releases before 2.4.0 are described on [GitHub Releases](https://github.com/darkhanakh/pg-kazsearch/releases).

## Unreleased

### Changed

- The stemmer takes about 46% less time per word and gives the same stems. In PostgreSQL `to_tsvector` takes 24% less and `kazakh_search_index` 16% less. The stemmer now compares only the suffixes that end in the last letter of a word (#41), and it no longer judges a candidate twice or repeats a pass that changed nothing.
- In the Rust library, `LayerDef` is built with `LayerDef::new`.

## 2.7.0

Every stem is the same as in 2.6.0, so there is nothing to reindex. When you upgrade from an older version, follow the notes of 2.6.0. Run `ALTER EXTENSION pg_kazsearch UPDATE`, then reconnect.

### Added

- [A page that runs the stemmer in the browser](https://darkhanakh.github.io/pg-kazsearch/). It searches a text that you paste and shows the parts of each word. The source is in `playground/` (#39).

### Changed

- Indexing is about twice as fast. On 200,000 Wikipedia passages `kazakh_search_index` takes 10.0 s instead of 21.5 s. Each connection remembers recent words in a table of at most 1 MB per dictionary (#36).
- A connection needs less memory for the dictionary: 0.7 MB instead of 1.9 MB, and with `keyboard = restore`, which `kazakh_search` uses, 1.0 MB instead of 10 MB. Its first search takes 5 ms instead of 23 ms (#37).
- In the Rust library, `FoldIndex` and `Lexicon::fold_index` are no longer public, and `Lexicon::insert` ignores a word of 128 bytes or more, which the stemmer never looks up (#37).

## 2.6.0

**Reindex after upgrading.** About 1.5% of the words in running text get a different stem. Until you reindex, searches can miss documents that contain those words. Rebuild your `tsvector` columns, and run `kazakh_search_index` again on each table that uses `kazakh_search`. The README section "Upgrading" has the commands.

### Added

- Docker tags `search`, `18-search` and `17-search`, which contain pg_textsearch, so `kazakh_search` works after one `docker run` (#34).

### Fixed

- All forms of a word now get the stem of the word itself. `салдары` gives `салдар` instead of `сал`, `адамға` gives `адам` instead of `ада`, and `сайты` gives `сайт` instead of `сай`. Before, a search for `адам` missed articles that say `адамға`. On the KazQAD test questions nDCG@10 rises from 0.288 to 0.291 (+0.0028, 95% CI +0.0006 to +0.0049) (#33).

## 2.5.0

If you use `keyboard = restore`, reindex after upgrading. The default `keyboard = exact` gives the same stems as 2.4.0.

### Added

- `kazakh_search(NULL::articles, 'query')` returns the best rows of a table for a Kazakh query, typed in Cyrillic, in Latin, or on a Russian keyboard. `kazakh_search_index` sets it up. They need PostgreSQL 17 or 18 and [pg_textsearch](https://github.com/timescale/pg_textsearch). On 132 human-judged news queries, Recall@10 is 0.663, against 0.547 for the query in the README quickstart (#30).
- `keyboard = restore` also covers Latin without diacritics: `mekteptin` finds `мектеп`. On the news corpus, 78.2% of words written this way get the right stem, up from 41.2% (#29).

### Fixed

- With `keyboard = restore`, a genitive typed without ң no longer turns into another word. `астананын` gives `астана` instead of `ас` ("food") (#29).
- `docker/Dockerfile`, which `just up` and `just hybrid-up` use, builds again on a clean machine (#27).

### Changed

- The compose files publish their ports on localhost only. They use the password `postgres`, and before this they were open to the network (#27).

## 2.4.0

**Reindex after upgrading.** About 2% of the words in running text get a different stem. Until you rebuild your `tsvector` columns, searches can miss documents that contain those words. The README section "Upgrading" has the commands.

### Added

- PostgreSQL 19 support, by Feng Ruohang (#21).
- `keyboard = restore`, for Kazakh typed on a Russian keyboard: `онимдери` finds `өнім`. It is off by default and works in PostgreSQL, Elasticsearch, and the command line (#6).
- `examples/hybrid-search.sql`, BM25 and vector search in one query (#5).
- `examples/rerank.py`, BM25 followed by a cross-encoder. On KazQAD this raises nDCG@10 from 0.288 to 0.445 (#23).

### Fixed

- Common words no longer get a made-up or unrelated stem: `еліміздің` gives `ел` instead of `еле`, `негізінде` gives `негіз` instead of `негііз`, and `берілді` gives `бер` instead of `бері` (#8, #10).
- Images built from `docker/Dockerfile` include the verb list `kaz_stems.dict.verbs`. The published images already had it (#7).

These fixes make stems correct, but they do not measurably change search scores. On the KazQAD test questions the difference from 2.3.0 is −0.0006 nDCG@10 (95% CI −0.0036 to +0.0025).

### Changed

- Building from source needs `cargo-pgrx` 0.20.1 and Rust 1.99.1 or newer. PostgreSQL 14 can no longer be built.
- The Elasticsearch 8.19 plugin is built for 8.19.27 instead of 8.19.18. A plugin loads only on its exact version, so upgrade Elasticsearch first or build the ZIP for your version.
- The documentation no longer calls this the first Kazakh stemmer. The README compares it with three earlier ones (#22).
