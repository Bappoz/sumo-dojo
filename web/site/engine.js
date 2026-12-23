// Thin wrapper over the WebAssembly module: typed arrays in, typed arrays out.
export async function load() {
  const response = await fetch("dojo.wasm");
  if (!response.ok) throw new Error(`dojo.wasm: HTTP ${response.status}`);
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {});
  const wasm = instance.exports;
  // memory can grow at any call, so views are never kept
  const read = (pointer, length) => new Float32Array(wasm.memory.buffer, pointer, length).slice();
  const write = (values) => {
    const pointer = wasm.io(values.length); // before touching the buffer: this call may replace it
    new Float32Array(wasm.memory.buffer, pointer, values.length).set(values);
  };
  return {
    params: wasm.params(),
    trainNew: (seed, pairs, matches) => wasm.train_new(seed, pairs, matches),
    trainResume: (weights, seed, pairs, matches, generation) => (write(weights), Boolean(wasm.train_resume(seed, pairs, matches, generation))),
    reward: (r) => wasm.train_reward(r.hunt, r.push, r.caution, r.haste),
    pack: () => read(wasm.train_pack(), wasm.io_len()),
    unpack: (values) => (write(values), Boolean(wasm.train_unpack())),
    score: (index) => wasm.train_score(index),
    update: (scores) => (write(scores), wasm.train_update()),
    center: () => read(wasm.train_center(), wasm.params()),
    exam(weights, kind, matches, offset) {
      write(weights);
      const packed = wasm.exam_script(kind, matches, offset);
      return [packed >> 16, (packed >> 8) & 255, packed & 255];
    },
    showNew: (seed, spread, limit) => wasm.show_new(seed, spread, limit),
    showPlayer: (who, kind, seed, weights) => (weights && write(weights), Boolean(wasm.show_player(who, kind, seed))),
    drive: (who, left, right) => wasm.show_drive(who, left, right),
    step: () => wasm.show_step(),
    view: () => read(wasm.show_view(), wasm.io_len()),
    gridNew: (k) => wasm.grid_new(k),
    gridStep: () => read(wasm.grid_step(), wasm.io_len()),
    header(weights) {
      write(weights);
      const pointer = wasm.export_header();
      return new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, pointer, wasm.text_len()));
    },
  };
}
