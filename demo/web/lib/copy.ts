export type Lang = "kk" | "en"

export const copy = {
  kk: {
    title: "Қазақша іздеу",
    intro:
      "Қазақша Уикипедияның 233 325 мақаласынан іздеп көріңіз. Нәтиже екі тізімде шығады: PostgreSQL-дің кәдімгі іздеуі және pg_kazsearch кеңейтімімен іздеу.",
    placeholder: "Не іздейсіз?",
    submit: "Іздеу",
    plain: "Кәдімгі іздеу",
    plainNote: "Сөзді жазылған күйінде іздейді",
    kazakh: "pg_kazsearch",
    kazakhNote: "Сөздің түбірін тауып іздейді",
    nothing: "Ештеңе табылмады",
    score:
      "Іздеу сапасы KazQAD жинағының 1 929 сұрағы бойынша бағаланды (nDCG@10): кәдімгі іздеу — 0,237, pg_kazsearch — 0,316.",
    source: "Мәтіндер Қазақша Уикипедиядан алынған (CC BY-SA).",
    other: "English",
  },
  en: {
    title: "Kazakh search",
    intro:
      "Search 233,325 articles of Kazakh Wikipedia. You get two lists from the same PostgreSQL with the same ranking: ordinary search, and search with the pg_kazsearch extension.",
    placeholder: "Type a word or a question in Kazakh",
    submit: "Search",
    plain: "Ordinary search",
    plainNote: "Matches words as you typed them",
    kazakh: "pg_kazsearch",
    kazakhNote: "Finds the root of each word first",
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
    note: { kk: "жалғаулы сөз", en: "“our cosmonauts”" },
  },
  {
    query: "қазақстандағы өзендер",
    note: { kk: "сөз тіркесі", en: "“rivers in Kazakhstan”" },
  },
  {
    query: "казакстаннын калалары",
    note: { kk: "орыс пернетақтасымен", en: "Russian keyboard" },
  },
  { query: "qazaq handary", note: { kk: "латын әрпімен", en: "Latin script" } },
]
