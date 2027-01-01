import { createStemmer } from "./stemmer.js"

const SAMPLE =
  "Хорсберг аралы - Австралия аумағында орналасқан Үнді мұхитындағы Кокос аралдарындағы адам тұрмайтын арал. Норт-Килинг атоллынан оңтүстікке 25 км, Перттан солтүстік батысқа 2940 км, Дарвиннан батысқа 3695 км, Рождество аралынан оңтүстік батысқа 960 км, Ява және Суматра аралдарынан оңтүстік батысқа 1000 км жерде орналасқан. Аралда теңіз құстары өмір сүреді. Аралдағы флора басқа аралдардан аса ерекшеленбейді, көбінесе пальма туысына жататын біржарнақтылар кең таралған."

const COPY = {
  kk: {
    title: "Қазақша сөз іздеу",
    intro: "Мәтіннен сөз іздеп көріңіз. pg_kazsearch сөздің түбірін тауып, оның басқа тұлғаларын да көрсетеді.",
    query: "Не іздейсіз?",
    plain: "Кәдімгі іздеу",
    loading: "Жүктелуде…",
    failed: "Жүктелмеді. Бетті жаңартып көріңіз.",
    hint: "Құрамын көру үшін сөзді басыңыз.",
    edit: "Мәтінді өзгерту",
    done: "Дайын",
    privacy: "Іздеу браузеріңізде жүреді, мәтін ешқайда жіберілмейді.",
    source: "Мәтін Қазақша Уикипедиядан алынған:",
    dictionary: "Сөздік:",
    other: "English",
    root: "түбір",
    plural: "көптік жалғауы",
    possessive: "тәуелдік жалғауы",
    case: "септік жалғауы",
    person: "жіктік жалғауы",
    derivation: "сөз тудырушы жұрнақ",
    voice: "етіс жұрнағы",
    negation: "болымсыз етістік жұрнағы",
    verb: "етістік жұрнағы",
    ending: "қосымша",
    stem: "Түбірі:",
    spelling: "Қазақша жазылуы:",
    examples: ["арал", "аралдар", "орналаскан", "teniz"],
    notes: ["", "", "орыс пернетақтасымен", "латын әрпімен"],
  },
  en: {
    title: "Kazakh word search",
    intro: "Search for a word in the text. pg_kazsearch finds the root of the word and shows its other forms too.",
    query: "Type a Kazakh word",
    plain: "Ordinary search",
    loading: "Loading…",
    failed: "Loading failed. Try to reload the page.",
    hint: "Click a word to see its parts.",
    edit: "Change the text",
    done: "Done",
    privacy: "The search runs in your browser. The text is not sent anywhere.",
    source: "The text is from Kazakh Wikipedia:",
    dictionary: "Dictionary:",
    other: "Қазақша",
    root: "root",
    plural: "plural",
    possessive: "possessive",
    case: "case",
    person: "person",
    derivation: "word-forming",
    voice: "voice",
    negation: "negation",
    verb: "verb form",
    ending: "ending",
    stem: "Root:",
    spelling: "Kazakh spelling:",
    examples: ["арал", "аралдар", "орналаскан", "teniz"],
    notes: ["“island”", "“islands”", "Russian keyboard", "Latin script"],
  },
}

// The same words that PostgreSQL would cut out of the text.
const WORD = /[\p{L}\p{M}]+(?:-[\p{L}\p{M}]+)*/gu

const $ = (id) => document.getElementById(id)
const make = (tag, text, className) => {
  const element = document.createElement(tag)
  element.textContent = text
  if (className) element.className = className
  return element
}

let language = new URLSearchParams(location.search).get("lang") === "en" ? "en" : "kk"
let stemmer
let text = SAMPLE
let chosen = null

function translate() {
  const t = COPY[language]
  document.documentElement.lang = language
  document.title = `${t.title} · pg_kazsearch`
  for (const element of document.querySelectorAll("[data-t]")) element.textContent = t[element.dataset.t]
  $("query").placeholder = t.query
  $("query").ariaLabel = t.query
  $("language").textContent = t.other
  $("edit").textContent = $("editor").hidden ? t.edit : t.done
  $("examples").replaceChildren(
    ...t.examples.map((example, i) => {
      const button = make("button", example)
      button.type = "button"
      if (t.notes[i]) button.append(" ", make("small", t.notes[i]))
      button.addEventListener("click", () => {
        $("query").value = example
        search()
      })
      return button
    })
  )
}

/** Draw the text again, with a button for each word. */
function drawText() {
  const words = [...text.matchAll(WORD)]
  const stems = stemmer.stems(words.map((match) => match[0]))
  const nodes = []
  let end = 0
  words.forEach((match, i) => {
    nodes.push(text.slice(end, match.index))
    const button = make("button", match[0])
    button.type = "button"
    button.dataset.stem = stems[i]
    nodes.push(button)
    end = match.index + match[0].length
  })
  nodes.push(text.slice(end))
  $("text").replaceChildren(...nodes)
  choose(null)
  search()
}

function search() {
  const asked = $("query").value.match(WORD) ?? []
  const typed = new Set(asked.map((word) => word.toLowerCase()))
  const roots = new Set(stemmer.stems(asked))
  let plain = 0
  let stemmed = 0
  for (const button of $("text").querySelectorAll("button")) {
    const exact = typed.has(button.textContent.toLowerCase())
    const hit = roots.has(button.dataset.stem)
    button.classList.toggle("exact", exact)
    button.classList.toggle("hit", hit)
    plain += exact
    stemmed += hit
  }
  $("plain").textContent = asked.length ? plain : "–"
  $("stemmed").textContent = asked.length ? stemmed : "–"
}

/** Show the parts of a word, or nothing. */
function choose(button) {
  chosen?.removeAttribute("aria-pressed")
  chosen = button
  $("word").hidden = !button
  if (!button) return
  button.setAttribute("aria-pressed", "true")
  const t = COPY[language]
  const word = button.textContent
  const { stem, spelling, parts } = stemmer.analyze(word)
  const list = document.createElement("ol")
  const shown = parts.length ? parts : [{ text: spelling, kind: spelling === stem ? "root" : "" }]
  for (const part of shown) {
    const item = make("li", "", part.kind)
    item.append(make("b", part.text), make("span", t[part.kind] ?? ""))
    list.append(item)
  }
  const rows = [list]
  // The word can spell its root differently: кітаб-ы comes from кітап.
  if (shown[0].text !== stem) {
    const line = make("p", `${t.stem} `)
    line.append(make("strong", stem))
    rows.push(line)
  }
  if (spelling !== word.toLowerCase()) rows.unshift(make("p", `${t.spelling} ${spelling}`, "muted"))
  $("word").replaceChildren(...rows)
}

$("query").addEventListener("input", search)
$("text").addEventListener("click", (event) => {
  const button = event.target.closest("button")
  if (button) choose(button === chosen ? null : button)
})
$("language").addEventListener("click", () => {
  language = language === "kk" ? "en" : "kk"
  history.replaceState(null, "", language === "en" ? "?lang=en" : location.pathname)
  translate()
  choose(chosen)
})
$("edit").addEventListener("click", () => {
  const editing = $("editor").hidden
  if (editing) $("editor").value = text
  else text = $("editor").value
  $("editor").hidden = !editing
  $("text").hidden = editing
  $("hint").hidden = editing
  if (editing) $("editor").focus()
  else drawText()
  translate()
})

translate()
try {
  const load = async (path) => {
    const response = await fetch(path)
    if (!response.ok) throw new Error(`${path}: ${response.status}`)
    return new Uint8Array(await response.arrayBuffer())
  }
  const files = ["kazsearch.wasm", "kaz_stems.dict", "kaz_stems.dict.verbs"]
  stemmer = await createStemmer(...(await Promise.all(files.map(load))))
  $("status").hidden = true
  $("text").hidden = false
  $("query").disabled = false
  $("edit").disabled = false
  $("query").value = COPY[language].examples[0]
  drawText()
} catch (error) {
  console.error(error)
  $("status").dataset.t = "failed"
  $("status").textContent = COPY[language].failed
}
