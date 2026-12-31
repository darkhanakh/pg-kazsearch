import Link from "next/link"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { copy, examples, type Lang } from "@/lib/copy"
import { search, type Hit } from "@/lib/search"
import { cn } from "@/lib/utils"

const MAX_QUERY = 200

function href(query: string, lang: Lang) {
  const params = new URLSearchParams()
  if (query) params.set("q", query)
  if (lang !== "kk") params.set("lang", lang)
  return `/?${params}`
}

function Results({
  className,
  name,
  note,
  hits,
  nothing,
}: {
  className?: string
  name: string
  note: string
  hits: Hit[]
  nothing: string
}) {
  return (
    <section className={cn("min-w-0", className)}>
      <h2 className="font-medium">{name}</h2>
      <p className="border-b pb-3 text-sm text-muted-foreground">{note}</p>
      {hits.length === 0 && (
        <p className="py-10 text-center text-muted-foreground">{nothing}</p>
      )}
      <ol lang="kk">
        {hits.map((hit) => (
          <li key={hit.pageId} className="border-b py-4 last:border-b-0">
            <a
              href={`https://kk.wikipedia.org/?curid=${hit.pageId}`}
              target="_blank"
              rel="noreferrer"
              className="font-medium underline-offset-4 hover:underline"
            >
              {hit.title}
            </a>
            <p className="mt-1 text-sm leading-relaxed break-words text-muted-foreground">
              {hit.snippet.map((part, i) =>
                part.match ? (
                  <mark
                    key={i}
                    className="rounded-sm bg-foreground/10 px-0.5 text-foreground"
                  >
                    {part.text}
                  </mark>
                ) : (
                  part.text
                )
              )}
            </p>
          </li>
        ))}
      </ol>
    </section>
  )
}

export default async function Page({ searchParams }: PageProps<"/">) {
  const params = await searchParams
  const lang: Lang = params.lang === "en" ? "en" : "kk"
  const t = copy[lang]
  const query = (typeof params.q === "string" ? params.q : "")
    .replaceAll("\0", "")
    .trim()
    .slice(0, MAX_QUERY)
  const results = query
    ? await Promise.all([search("plain", query), search("kazakh", query)])
    : null

  return (
    <div
      lang={lang}
      className="mx-auto flex min-h-svh max-w-5xl flex-col px-4 py-10 sm:px-6"
    >
      <header>
        <div className="flex items-baseline justify-between gap-4">
          <h1 className="text-2xl font-semibold tracking-tight">
            <Link href={href("", lang)}>{t.title}</Link>
          </h1>
          <Link
            href={href(query, lang === "kk" ? "en" : "kk")}
            className="text-sm text-muted-foreground underline-offset-4 hover:underline"
          >
            {t.other}
          </Link>
        </div>
        <p className="mt-2 max-w-2xl text-muted-foreground">{t.intro}</p>
      </header>

      <form action="/" className="mt-6 flex gap-2">
        {lang !== "kk" && <input type="hidden" name="lang" value={lang} />}
        <Input
          key={query}
          name="q"
          type="search"
          lang="kk"
          defaultValue={query}
          maxLength={MAX_QUERY}
          placeholder={t.placeholder}
          aria-label={t.placeholder}
          autoFocus={!query}
          required
          className="h-11 px-3.5 md:text-base"
        />
        <Button type="submit" className="h-11 px-5">
          {t.submit}
        </Button>
      </form>

      <ul className="mt-3 flex flex-wrap gap-2">
        {examples.map((example) => (
          <li key={example.query}>
            <Button
              variant="outline"
              size="sm"
              nativeButton={false}
              render={<Link href={href(example.query, lang)} />}
            >
              <span lang="kk">{example.query}</span>
              <span className="text-muted-foreground">
                {example.note[lang]}
              </span>
            </Button>
          </li>
        ))}
      </ul>

      {results && (
        <main className="mt-10 grid gap-x-10 gap-y-12 md:grid-cols-2">
          <Results
            name={t.plain}
            note={t.plainNote}
            hits={results[0]}
            nothing={t.nothing}
          />
          <Results
            className="max-md:order-first"
            name={t.kazakh}
            note={t.kazakhNote}
            hits={results[1]}
            nothing={t.nothing}
          />
        </main>
      )}

      <footer className="mt-auto space-y-1 pt-16 text-sm text-muted-foreground">
        <p>{t.score}</p>
        <p>
          {t.source}{" "}
          <a
            href="https://github.com/darkhanakh/pg-kazsearch"
            className="underline underline-offset-4 hover:text-foreground"
          >
            GitHub
          </a>
        </p>
      </footer>
    </div>
  )
}
