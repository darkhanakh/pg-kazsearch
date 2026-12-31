-- Upgrade pg_kazsearch 2.4.0 -> 2.5.0
--
-- Adds kazakh_search_index() and kazakh_search().  This is a copy of
-- kazakh_search.sql; CI compares an upgraded database with a fresh one.

CREATE TEXT SEARCH DICTIONARY kazakh_search_dict (
    TEMPLATE = pg_kazsearch_template,
    lexicon = kaz_stems,
    keyboard = restore
);

CREATE TEXT SEARCH CONFIGURATION kazakh_search_cfg (COPY = kazakh_cfg);

ALTER TEXT SEARCH CONFIGURATION kazakh_search_cfg
    ALTER MAPPING REPLACE pg_kazsearch_dict WITH kazakh_search_dict;

CREATE FUNCTION kazakh_search_index(tbl regclass, body name, title name DEFAULT NULL)
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    target    pg_class;
    tbl_schema name;
    text_expr text := format('coalesce(%I::text, '''')', body);
    old_index regclass;
    prefix    text;
BEGIN
    IF NOT EXISTS (SELECT FROM pg_extension WHERE extname = 'pg_textsearch') THEN
        RAISE EXCEPTION 'kazakh_search needs the pg_textsearch extension'
            USING ERRCODE = 'undefined_object',
                  HINT = 'Install pg_textsearch, add it to shared_preload_libraries, restart PostgreSQL, and run CREATE EXTENSION pg_textsearch.';
    END IF;
    SELECT * INTO target FROM pg_class WHERE oid = tbl;
    SELECT nspname INTO tbl_schema FROM pg_namespace WHERE oid = target.relnamespace;
    IF target.relkind NOT IN ('r', 'm') THEN
        RAISE EXCEPTION '% is not an ordinary table or a materialized view', tbl
            USING ERRCODE = 'wrong_object_type';
    END IF;

    FOR old_index IN
        SELECT i.indexrelid FROM pg_index i
        WHERE i.indrelid = tbl
          AND obj_description(i.indexrelid, 'pg_class') IN ('kazakh_search text', 'kazakh_search title')
    LOOP
        EXECUTE format('DROP INDEX %s', old_index);
    END LOOP;

    IF title IS NOT NULL THEN
        text_expr := format('coalesce(%I::text, '''') || E''\n'' || %s', title, text_expr);
    END IF;
    prefix := 'kazakh_search_' || target.oid;

    -- With the default b = 0.75, BM25 ranks very short rows too high.
    EXECUTE format('CREATE INDEX %I ON %s USING bm25 ((%s)) WITH (text_config = %L, b = 0.3)',
                   prefix || '_text', tbl, text_expr, '@extschema@.kazakh_search_cfg');
    EXECUTE format('COMMENT ON INDEX %I.%I IS ''kazakh_search text''', tbl_schema, prefix || '_text');
    IF title IS NOT NULL THEN
        EXECUTE format('CREATE INDEX %I ON %s USING bm25 ((coalesce(%I::text, ''''))) WITH (text_config = %L)',
                       prefix || '_title', tbl, title, '@extschema@.kazakh_search_cfg');
        EXECUTE format('COMMENT ON INDEX %I.%I IS ''kazakh_search title''', tbl_schema, prefix || '_title');
    END IF;
END
$$;

COMMENT ON FUNCTION kazakh_search_index(regclass, name, name) IS
    'Create, or replace, the indexes that kazakh_search() needs on a table';

-- Only an index scan leaves out the rows that do not match and sets
-- bm25_get_current_score(), so the planner must not choose a sequential scan,
-- which it prefers on a small table.  ONLY is there for the same reason: child
-- tables are not in the index.
CREATE FUNCTION kazakh_search(tbl anyelement, query text, max_results int DEFAULT 10)
RETURNS SETOF anyelement
LANGUAGE plpgsql STABLE ROWS 10
SET search_path = pg_catalog, pg_temp
SET enable_seqscan = off
SET enable_indexscan = on
AS $$
DECLARE
    rel         regclass := (SELECT nullif(typrelid, 0) FROM pg_type WHERE oid = pg_typeof(tbl));
    text_index  regclass;
    title_index regclass;
    ts          name := (SELECT nspname FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace
                         WHERE extname = 'pg_textsearch');
    title_expr  text;
    title_hits  text := '';
BEGIN
    IF rel IS NULL THEN
        RAISE EXCEPTION 'the first argument of kazakh_search must name a table, as in NULL::articles'
            USING ERRCODE = 'invalid_parameter_value';
    END IF;
    SELECT max(indexrelid) FILTER (WHERE note = 'kazakh_search text'),
           max(indexrelid) FILTER (WHERE note = 'kazakh_search title')
    INTO text_index, title_index
    FROM (SELECT indexrelid, obj_description(indexrelid, 'pg_class') AS note
          FROM pg_index WHERE indrelid = rel AND indisvalid) i;
    IF text_index IS NULL OR ts IS NULL THEN
        RAISE EXCEPTION '% has no kazakh_search index', rel
            USING ERRCODE = 'object_not_in_prerequisite_state',
                  HINT = format('Run: SELECT kazakh_search_index(%L, body => ''...'', title => ''...'');', rel);
    END IF;

    IF query IS NULL THEN
        RETURN;
    END IF;

    -- pg_textsearch looks up bm25_get_current_score() through search_path.
    -- The SET clause of this function restores the old value.
    PERFORM set_config('search_path', format('pg_catalog, %I, pg_temp', ts), true);

    title_expr := coalesce(pg_get_indexdef(title_index, 1, false), '''''');
    IF title_index IS NOT NULL THEN
        title_hits := format(
            'UNION ALL (SELECT t.ctid, 0 FROM ONLY %s t ORDER BY %s OPERATOR(%I.<@>) %I.to_bm25query(%L, %L) LIMIT 30)',
            rel, title_expr, ts, ts, query, title_index);
    END IF;

    -- The best rows by text and the best by title, reordered by BM25 plus how
    -- much of the title and of the query match each other.  The BM25 scans must
    -- stay plain subqueries: in a WITH clause pg_textsearch stems every row
    -- again to compute its score.
    RETURN QUERY EXECUTE format($q$
        SELECT t.*
        FROM (
            SELECT u.ctid AS row_id, max(u.bm25) AS bm25
            FROM (
                (SELECT t.ctid, -%1$I.bm25_get_current_score() AS bm25
                 FROM ONLY %2$s t
                 ORDER BY %3$s OPERATOR(%1$I.<@>) %1$I.to_bm25query(%4$L, %5$L)
                 LIMIT greatest(100, %6$L::int))
                %7$s
            ) u
            GROUP BY u.ctid
        ) c
        JOIN ONLY %2$s t ON t.ctid = c.row_id
        CROSS JOIN (SELECT tsvector_to_array(to_tsvector('@extschema@.kazakh_search_cfg', %4$L)) AS terms) q
        CROSS JOIN LATERAL (
            SELECT tsvector_to_array(to_tsvector('@extschema@.kazakh_search_cfg', %8$s)) AS terms
            FROM (SELECT t.*) r
        ) title
        CROSS JOIN LATERAL (
            SELECT count(*) AS shared FROM unnest(title.terms) term WHERE term = ANY (q.terms)
        ) m
        ORDER BY c.bm25 + 14 * coalesce(
                     power(m.shared, 2) / nullif(cardinality(title.terms) * cardinality(q.terms), 0), 0) DESC,
                 c.row_id
        LIMIT %6$L::int
    $q$, ts, rel, pg_get_indexdef(text_index, 1, false), query, text_index, max_results, title_hits, title_expr);
END
$$;

COMMENT ON FUNCTION kazakh_search(anyelement, text, int) IS
    'Rows of a table that match a Kazakh query, best first: SELECT * FROM kazakh_search(NULL::articles, ''...'')';
