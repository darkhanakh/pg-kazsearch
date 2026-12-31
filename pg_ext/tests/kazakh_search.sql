-- Tests for kazakh_search().  Run on a server that has pg_kazsearch and
-- pg_textsearch: psql -v ON_ERROR_STOP=1 -f pg_ext/tests/kazakh_search.sql
-- Everything is rolled back.
\set VERBOSITY terse
\set QUIET on
SET client_min_messages = warning;
BEGIN;

CREATE FUNCTION pg_temp.check_that(what text, got anyelement, want anyelement) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    IF got IS DISTINCT FROM want THEN
        RAISE EXCEPTION '%: got %, want %', what, got, want;
    END IF;
END $$;

-- The error message of a statement, or null when it succeeds.
CREATE FUNCTION pg_temp.error_of(statement text) RETURNS text
LANGUAGE plpgsql AS $$
BEGIN
    EXECUTE statement;
    RETURN NULL;
EXCEPTION WHEN OTHERS THEN
    RETURN SQLERRM;
END $$;

CREATE TABLE articles (id int PRIMARY KEY, junk int, title varchar(200), body text, terms int, bm25 text);
ALTER TABLE articles DROP COLUMN junk;
INSERT INTO articles (id, title, body) VALUES
    (1, 'Қазақстан өзендері', 'Ертіс, Жайық және Сырдария.'),
    (2, 'Шекаралық өзендер', 'Екі мемлекеттің арасымен ағатын өзендер.'),
    (3, 'Ғарышкер', 'Ғарышкерлердің күнделікті жұмысы.'),
    (4, NULL, 'Мектептеріміздегі оқушылар жарысқа қатысты.'),
    (5, 'Өнім сапасы', NULL),
    (6, NULL, NULL);

SELECT pg_temp.check_that('search before setup is refused',
    pg_temp.error_of($$SELECT * FROM kazakh_search(NULL::articles, 'өзен')$$), 'public.articles has no kazakh_search index');

SELECT kazakh_search_index('articles', body => 'body', title => 'title');

SELECT pg_temp.check_that('inflected query, title match first',
    (SELECT array_agg(id) FROM kazakh_search(NULL::articles, 'қазақстандағы өзендер')), ARRAY[1, 2]);
SELECT pg_temp.check_that('another form of the word',
    (SELECT array_agg(id) FROM kazakh_search(NULL::articles, 'ғарышкерлеріміз')), ARRAY[3]);
SELECT pg_temp.check_that('row without a title',
    (SELECT array_agg(id) FROM kazakh_search(NULL::articles, 'мектеп')), ARRAY[4]);
SELECT pg_temp.check_that('Russian keyboard, row without a body',
    (SELECT array_agg(id) FROM kazakh_search(NULL::articles, 'онимдери')), ARRAY[5]);
SELECT pg_temp.check_that('Latin script',
    (SELECT array_agg(id) FROM kazakh_search(NULL::articles, 'mektepter')), ARRAY[4]);
SELECT pg_temp.check_that('max_results',
    (SELECT count(*)::int FROM kazakh_search(NULL::articles, 'өзен', 1)), 1);
SELECT pg_temp.check_that('whole rows come back',
    (SELECT title::text FROM kazakh_search(NULL::articles, 'ғарышкер')), 'Ғарышкер');

SELECT pg_temp.check_that(format('nothing is found for %L', q),
    (SELECT count(*)::int FROM kazakh_search(NULL::articles, q)), 0)
FROM unnest(ARRAY['', '   ', 'және', 'жоқсөз', NULL, '🙂']) q;
SELECT pg_temp.check_that('quotes and format characters are data',
    (SELECT array_agg(id) FROM kazakh_search(NULL::articles, $$өнім' %s %1$I \ $q$ "$$)), ARRAY[5]);

INSERT INTO articles (id, title, body) VALUES (7, 'Ғарышкерлер күні', '12 сәуір.');
DELETE FROM articles WHERE id = 3;
SELECT pg_temp.check_that('new rows are found and deleted rows are not',
    (SELECT array_agg(id) FROM kazakh_search(NULL::articles, 'ғарышкер')), ARRAY[7]);

ALTER TABLE articles RENAME COLUMN title TO headline;
ALTER TABLE articles RENAME TO news;
SELECT pg_temp.check_that('renamed table and column',
    (SELECT array_agg(id) FROM kazakh_search(NULL::news, 'қазақстандағы өзендер')), ARRAY[1, 2]);

SELECT kazakh_search_index('news', body => 'body');
SELECT pg_temp.check_that('setup replaces the old indexes',
    (SELECT count(*)::int FROM pg_index WHERE indrelid = 'news'::regclass), 2);
SELECT pg_temp.check_that('search without a title',
    (SELECT array_agg(id) FROM kazakh_search(NULL::news, 'өзендердің')), ARRAY[2]);

CREATE SCHEMA "Менің схемам";
CREATE TABLE "Менің схемам"."Ескі ""кесте""" ("Мәтін бағаны" text);
INSERT INTO "Менің схемам"."Ескі ""кесте""" VALUES ('Алмалы ауданы');
SELECT kazakh_search_index('"Менің схемам"."Ескі ""кесте"""', body => 'Мәтін бағаны');
SELECT pg_temp.check_that('names that need quotes',
    (SELECT count(*)::int FROM kazakh_search(NULL::"Менің схемам"."Ескі ""кесте""", 'аудандар')), 1);

CREATE MATERIALIZED VIEW recent AS SELECT id, body FROM news;
SELECT kazakh_search_index('recent', body => 'body');
SELECT pg_temp.check_that('materialized view',
    (SELECT array_agg(id) FROM kazakh_search(NULL::recent, 'оқушы')), ARRAY[4]);

CREATE TABLE many AS SELECT g AS id, 'Мектеп туралы мәтін ' || g AS body FROM generate_series(1, 300) g;
SELECT kazakh_search_index('many', body => 'body');
SELECT pg_temp.check_that('more than 100 results',
    (SELECT count(DISTINCT id)::int FROM kazakh_search(NULL::many, 'мектептер', 250)), 250);

CREATE TABLE parent (id int, body text);
CREATE TABLE child () INHERITS (parent);
INSERT INTO parent VALUES (1, 'Мектеп ашылды');
INSERT INTO child VALUES (2, 'Мектеп жабылды');
SELECT kazakh_search_index('parent', body => 'body');
SELECT pg_temp.check_that('child tables are left out',
    (SELECT array_agg(id) FROM kazakh_search(NULL::parent, 'мектеп')), ARRAY[1]);
SELECT pg_temp.check_that('child tables add no false matches',
    (SELECT count(*)::int FROM kazakh_search(NULL::parent, 'алма')), 0);

SET LOCAL enable_indexscan = off;
SELECT pg_temp.check_that('planner settings of the caller do not matter',
    (SELECT count(*)::int FROM kazakh_search(NULL::parent, 'алма')), 0);
RESET enable_indexscan;

CREATE TABLE parts (body text) PARTITION BY LIST (body);
SELECT pg_temp.check_that('partitioned table',
    pg_temp.error_of($$SELECT kazakh_search_index('parts', body => 'body')$$),
    'public.parts is not an ordinary table or a materialized view');
SELECT pg_temp.check_that('not a table',
    pg_temp.error_of($$SELECT * FROM kazakh_search(1, 'өзен')$$),
    'the first argument of kazakh_search must name a table, as in NULL::articles');

ROLLBACK;
\echo kazakh_search: all tests passed
