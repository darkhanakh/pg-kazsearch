export type Lang = "kk" | "en"

export const copy = {
  kk: {
    title: "Қазақша іздеу",
    intro:
      "Қазақ Уикипедиясының 233 327 мақаласынан іздеңіз. Екі жақта да бір PostgreSQL, айырмашылығы тек pg_kazsearch кеңейтуінде.",
    placeholder: "Сөз немесе сұрақ жазыңыз",
    submit: "Іздеу",
    plain: "Қарапайым іздеу",
    plainNote: "PostgreSQL, кеңейтусіз",
    kazakh: "pg_kazsearch",
    kazakhNote: "Қазақ тілінің жалғауларын түсінеді",
    nothing: "Ештеңе табылмады",
    score:
      "KazQAD жинағының 1 929 сұрағы бойынша іздеу сапасы (nDCG@10): қарапайым іздеуде 0,237, pg_kazsearch-пен 0,316.",
    source: "Мәтіндер: Қазақ Уикипедиясы, CC BY-SA.",
    other: "English",
  },
  en: {
    title: "Kazakh search",
    intro:
      "Search 233,327 articles of Kazakh Wikipedia. Both sides are the same PostgreSQL with the same ranking. Only the right side has the pg_kazsearch extension.",
    placeholder: "Type a word or a question in Kazakh",
    submit: "Search",
    plain: "Ordinary search",
    plainNote: "PostgreSQL without the extension",
    kazakh: "pg_kazsearch",
    kazakhNote: "Understands Kazakh word endings",
    nothing: "Nothing found",
    score:
      "Search quality on the 1,929 KazQAD test questions (nDCG@10): 0.237 for ordinary search, 0.316 with pg_kazsearch.",
    source: "Texts: Kazakh Wikipedia, CC BY-SA.",
    other: "Қазақша",
  },
} as const

export const examples: { query: string; note: Record<Lang, string> }[] = [
  {
    query: "ғарышкерлеріміз",
    note: { kk: "жалғаулар", en: "“our cosmonauts”" },
  },
  {
    query: "қазақстандағы өзендер",
    note: { kk: "екі сөз", en: "“rivers in Kazakhstan”" },
  },
  {
    query: "казакстаннын калалары",
    note: { kk: "орыс пернетақтасы", en: "Russian keyboard" },
  },
  { query: "qazaq handary", note: { kk: "латын әрпі", en: "Latin script" } },
]
