// Checks the built page's stemmer against the command line tool on every bench
// word: node playground/test.mjs (after playground/build.sh and `just cli`)
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"

import { createStemmer } from "./dist/stemmer.js"

const root = join(dirname(fileURLToPath(import.meta.url)), "..")
const dist = (name) => readFileSync(join(root, "playground/dist", name))
const stemmer = await createStemmer(dist("kazsearch.wasm"), dist("kaz_stems.dict"), dist("kaz_stems.dict.verbs"))

const input = readFileSync(join(root, "core/tests/bench_tokens.txt"), "utf8").trimEnd()
const words = input.split("\n")
const lexicon = join(root, "data/tsearch_data/kaz_stems.dict")
const cli = execFileSync(
  join(root, "target/release/kazsearch"),
  ["stem", "--stdin", "--keyboard", "restore", "--lexicon", lexicon],
  { input: `${input}\n`, encoding: "utf8", maxBuffer: 1 << 26 }
)
const want = cli.trimEnd().split("\n").map((line) => line.split("\t")[1])
const got = stemmer.stems(words)
assert.equal(got.length, want.length)
words.forEach((word, i) => assert.equal(got[i], want[i], word))

// Parts always spell the word, for every word.
for (const word of words) {
  const { spelling, parts } = stemmer.analyze(word)
  if (parts.length) assert.equal(parts.map((part) => part.text).join(""), spelling, word)
}

const shown = (word) => stemmer.analyze(word).parts.map((part) => `${part.text}:${part.kind}`).join(" ")
assert.equal(shown("аралдарынан"), "арал:root дар:plural ы:possessive нан:case")
assert.equal(stemmer.analyze("астананын").spelling, "астананың")
assert.equal(stemmer.analyze("teniz").stem, "теңіз")
console.log(`playground: ${words.length} words have the same stem as the command line tool`)
