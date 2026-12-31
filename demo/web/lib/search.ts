import { Pool } from "pg"

const pool = new Pool({
  connectionString:
    process.env.DATABASE_URL ??
    "postgresql://postgres:postgres@localhost:55439/kazwiki_demo",
  options: "-c default_transaction_read_only=on -c statement_timeout=5000",
})

export type Side = "plain" | "kazakh"

export type Hit = {
  pageId: number
  title: string
  snippet: { text: string; match: boolean }[]
}

const CONFIG: Record<Side, string> = {
  plain: "pg_catalog.simple",
  kazakh: "public.kazakh_kb_cfg",
}

// ts_headline marks matches with these. They cannot occur in the articles, so
// the snippet needs no HTML and no escaping.
const START = "\u0001"
const STOP = "\u0002"

// One result per article: its best passage.
function sql(side: Side) {
  return `
    SELECT h.page_id, h.title,
           ts_headline('${CONFIG[side]}', h.body, q.any_term,
                       'StartSel=${START}, StopSel=${STOP}, MinWords=18, MaxWords=32') AS snippet
    FROM (
      SELECT * FROM (
        SELECT DISTINCT ON (page_id) * FROM ${side}.search($1, 40)
        ORDER BY page_id, score DESC, id
      ) best
      ORDER BY score DESC, id LIMIT 6
    ) h,
    (SELECT to_tsquery('simple', string_agg(quote_literal(t), ' | ')) AS any_term
     FROM unnest(tsvector_to_array(to_tsvector('${CONFIG[side]}', $1))) t) q
    ORDER BY h.score DESC, h.id`
}

function splitMatches(headline: string): Hit["snippet"] {
  return headline.split(START).flatMap((part, i) => {
    if (i === 0) return [{ text: part, match: false }]
    const [match, rest = ""] = part.split(STOP)
    return [
      { text: match, match: true },
      { text: rest, match: false },
    ]
  })
}

export async function search(side: Side, query: string): Promise<Hit[]> {
  const { rows } = await pool.query(sql(side), [query])
  return rows.map((r) => ({
    pageId: r.page_id,
    title: r.title,
    snippet: splitMatches(r.snippet),
  }))
}
