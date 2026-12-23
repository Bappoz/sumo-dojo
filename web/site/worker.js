// Scores candidates. Everything about a candidate comes from the packed trainer and its number.
import { load } from "./engine.js";

const ready = load();
let epoch = 0;
onmessage = async ({ data }) => {
  try {
    const dojo = await ready;
    if (data.kind === "pack") {
      epoch = data.epoch;
      if (!dojo.unpack(data.pack)) throw new Error("the trainer did not survive the trip");
    } else if (data.kind === "score") {
      postMessage({ kind: "score", epoch, scores: data.list.map((i) => dojo.score(i)), list: data.list });
    } else if (data.kind === "exam") {
      const tables = [0, 1, 2].map((k) => dojo.exam(data.weights, k, data.matches, data.offset));
      postMessage({ kind: "exam", epoch: data.epoch, generation: data.generation, tables });
    }
  } catch (error) {
    postMessage({ kind: "error", epoch, message: String(error) });
  }
};
