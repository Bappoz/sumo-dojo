// Runs the built module outside the browser: the champion must win, and training must learn.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import assert from "node:assert/strict";

const dist = process.argv[2] ?? "web/dist";
globalThis.fetch = async (name) => new Response(await readFile(join(dist, name)));
const { load } = await import(new URL("site/engine.js", import.meta.url));
const dojo = await load();

const album = await readFile(join(dist, "champion.bin"));
const size = 4 + 4 * dojo.params;
const count = album.readUInt32LE(0);
assert.equal(album.length, 4 + count * size, "album size");
const weights = (i) => new Float32Array(album.buffer.slice(album.byteOffset + 8 + i * size, album.byteOffset + 4 + (i + 1) * size));

const champion = weights(count - 1);
const tables = [0, 1, 2].map((kind) => dojo.exam(champion, kind, 100, 70_000));
console.log("champion against idle, wander, hunter (wins, draws, losses):", tables);
assert(tables[0][0] >= 95, "beats a parked robot");
assert(tables[1][0] >= 70, "beats the wanderer");
assert(tables[2][0] >= 60, "beats the hunter");
assert(dojo.header(champion).includes("dojo_step"), "exports C");

dojo.trainNew(5, 24, 6);
const before = dojo.exam(dojo.center(), 0, 60, 80_000)[0];
for (let g = 0; g < 30; g++) dojo.update(Float32Array.from({ length: 48 }, (_, i) => dojo.score(i)));
const after = dojo.exam(dojo.center(), 0, 60, 80_000)[0];
console.log(`30 generations: ${before} -> ${after} wins in 60 against a parked robot`);
assert(after > before + 15, "training learns");

dojo.trainResume(champion, 1, 8, 2, 700);
assert.deepEqual(dojo.center(), champion, "resumes from saved weights");
