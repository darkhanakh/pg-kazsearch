// The WebAssembly module and its dictionary. Used by the page and by test.mjs.

/**
 * @param {BufferSource} wasm
 * @param {Uint8Array} dictionary
 * @param {Uint8Array} verbs
 */
export async function createStemmer(wasm, dictionary, verbs) {
  const { instance } = await WebAssembly.instantiate(wasm)
  const rust = instance.exports
  const encoder = new TextEncoder()
  const decoder = new TextDecoder()

  // A call can grow the memory, which replaces `memory.buffer`. So the address
  // comes first and the buffer is read after it.
  const view = (address, length) => new Uint8Array(rust.memory.buffer, address, length)
  const write = (bytes) => {
    const address = rust.input(bytes.length)
    view(address, bytes.length).set(bytes)
  }
  const call = (name, text) => {
    write(encoder.encode(text))
    const length = rust[name]()
    const address = rust.output()
    return decoder.decode(view(address, length))
  }

  const both = new Uint8Array(dictionary.length + verbs.length)
  both.set(dictionary)
  both.set(verbs, dictionary.length)
  write(both)
  const words = rust.load(dictionary.length)

  return {
    words,
    /** The stem of each word, in the same order. @param {string[]} list */
    stems: (list) => (list.length ? call("stem", list.join("\n")).split("\n") : []),
    /** @param {string} word */
    analyze(word) {
      const [stem, spelling, ...lines] = call("analyze", word).split("\n")
      const parts = lines.map((line) => {
        const [text, kind] = line.split("\t")
        return { text, kind }
      })
      return { stem, spelling, parts }
    },
  }
}
