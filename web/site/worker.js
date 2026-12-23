// Scores candidates. Everything about a candidate comes from the packed trainer and its number.
import { load } from "./engine.js";

const ready = load();
onmessage = async ({ data }) => {
  try {
    const dojo = await ready;
    if (data.kind === "pack") dojo.unpack(data.pack);
    else if (data.kind === "score")
      postMessage({ kind: "score", from: data.from, scores: data.list.map((i) => dojo.score(i)), list: data.list });
    else if (data.kind === "exam")
      postMessage({ kind: "exam", generation: data.generation, tables: [0, 1, 2].map((k) => dojo.exam(data.weights, k, data.matches, data.offset)) });
  } catch (error) {
    postMessage({ kind: "error", message: String(error) });
  }
};
