import { load } from "./engine.js";
import { VIEW, chart, grid, match } from "./draw.js";
import { text } from "./text.js";

const $ = (id) => document.getElementById(id);
const STEP = 1 / 50;
const PAIRS = 48;
const MATCHES = 6;
const EXAM_EVERY = 5;
const SAVE = "sumo-dojo-1";

const wanted = new URLSearchParams(location.search).get("lang") ?? navigator.language;
let lang = wanted.startsWith("pt") ? "pt" : "en";
let t = text[lang];
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;

const state = {
  mode: "match",
  paused: still,
  robot: "champion",
  rival: 2,
  champion: [],
  yours: [],
  history: [],
  age: { champion: 0, yours: 0 },
  score: [0, 0],
  seed: 1,
  rate: 0,
};
let dojo;
let before, now, tracks, ended, fallen, target;
const keys = new Set();

// ---- match ----
const album = () => state[state.robot];
const brain = () => album()[Math.min(state.age[state.robot], album().length - 1)];

function nextMatch() {
  state.seed = (state.seed * 48271) % 2147483647;
  dojo.showNew(state.seed, 0.5, state.rival === 4 ? 30 : 12);
  dojo.showPlayer(0, 3, state.seed, brain().weights);
  dojo.showPlayer(1, state.rival, state.seed);
  before = now = dojo.view();
  tracks = [[], [], [], []];
  ended = 0;
  fallen = undefined;
}

function resetScore() {
  state.score = [0, 0];
  $("wins").textContent = $("losses").textContent = "0";
  $("status").textContent = "";
  nextMatch();
}

/** Turns "go to that point" or the arrows into motor commands for the red robot. */
function steer() {
  const [x, y, yaw] = now.subarray(19, 22);
  let gas = 0, turn = 0;
  if (target) {
    const [dx, dy] = [target[0] - x, target[1] - y];
    let error = Math.atan2(dy, dx) - yaw;
    error = Math.atan2(Math.sin(error), Math.cos(error));
    turn = Math.max(-1, Math.min(1, error * 1.6));
    gas = Math.hypot(dx, dy) < 0.06 ? 0 : Math.max(0, Math.cos(error));
  } else {
    gas = (keys.has("ArrowUp") ? 1 : 0) - (keys.has("ArrowDown") ? 1 : 0);
    turn = 0.6 * ((keys.has("ArrowLeft") ? 1 : 0) - (keys.has("ArrowRight") ? 1 : 0));
  }
  dojo.drive(1, gas - turn, gas + turn);
}

function stepMatch() {
  if (ended) {
    ended += STEP;
    if (ended > 1.4) nextMatch();
    return;
  }
  if (state.rival === 4) steer();
  before = now;
  const outcome = dojo.step();
  now = dojo.view();
  for (let i = 0; i < 2; i++) {
    const [x, y, yaw] = now.subarray(3 + i * 16, 6 + i * 16);
    for (const [j, side] of [[0, 0.0845], [1, -0.0845]]) {
      const track = tracks[i * 2 + j];
      track.push([x - side * Math.sin(yaw), y + side * Math.cos(yaw)]);
      if (track.length > 90) track.shift();
    }
  }
  if (!outcome) return;
  ended = STEP;
  fallen = outcome === 1 ? 1 : outcome === 2 ? 0 : undefined;
  if (outcome === 1) state.score[0]++;
  if (outcome === 2) state.score[1]++;
  $("wins").textContent = state.score[0];
  $("losses").textContent = state.score[1];
  $("status").textContent = outcome === 1 ? t.won : outcome === 2 ? t.lost[state.rival] : t.draw;
}

// ---- grid ----
let cells = new Float32Array(), cellCount = 0, gridTime = 0, gridMatch = 0, gridGeneration = 0;
function newGrid() {
  gridMatch = (gridMatch + 1) % MATCHES;
  cellCount = dojo.gridNew(gridMatch);
  gridGeneration = training.generation;
  gridTime = 0;
  cells = dojo.gridStep();
}
function stepGrid() {
  gridTime += STEP;
  cells = dojo.gridStep();
  let open = 0, won = 0;
  for (let i = 6; i < cells.length; i += 7) {
    open += cells[i] === 0;
    won += cells[i] === 1;
  }
  const label = t.grid(gridGeneration, won, cellCount);
  if ($("status").textContent !== label) $("status").textContent = label;
  if (!open || gridTime > 9) newGrid();
}

// ---- loop ----
let last = 0, debt = 0;
function frame(time) {
  requestAnimationFrame(frame);
  const passed = Math.min(0.1, (time - last) / 1000);
  last = time;
  if (!state.paused) debt += passed;
  while (debt >= STEP) {
    debt -= STEP;
    if (state.mode === "grid") stepGrid();
    else stepMatch();
  }
  if (state.mode === "grid") grid($("ring"), cells, cellCount);
  else {
    const fall = fallen === undefined ? 0 : Math.min(1, ended / 0.6);
    match($("ring"), before, now, ended ? 1 : debt / STEP, { tracks, sensors: true, fallen, fall, target });
    $("clock").textContent = `${now[0].toFixed(1)} s`;
  }
}

// ---- training ----
const training = { on: false, generation: 0, workers: [], waiting: [], scores: null, left: 0, marks: [], epoch: 0 };

function reward() {
  return Object.fromEntries(["hunt", "push", "caution", "haste"].map((id) => [id, Number($(id).value)]));
}

function startWorkers() {
  if (training.workers.length) return;
  // one core stays free for the page
  const count = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 4) - 1));
  for (let i = 0; i < count; i++) {
    const worker = new Worker(new URL("worker.js", import.meta.url), { type: "module" });
    worker.onmessage = ({ data }) => receive(worker, data);
    worker.onerror = () => fail();
    training.workers.push(worker);
  }
}

/** Forgets the generation in progress. Late answers carry an old epoch and are ignored. */
function abandon() {
  training.epoch++;
  training.on = false;
  training.scores = null;
  training.waiting = [];
}

function fail() {
  abandon();
  for (const worker of training.workers) worker.terminate();
  training.workers = [];
  training.failed = true;
  buttons();
  progress();
}

function generation() {
  dojo.reward(reward());
  const pack = dojo.pack();
  const total = 2 * PAIRS;
  training.scores = new Float32Array(total);
  training.left = total;
  training.waiting = Array.from({ length: Math.ceil(total / 4) }, (_, k) =>
    Array.from({ length: Math.min(4, total - 4 * k) }, (_, j) => 4 * k + j),
  );
  for (const worker of training.workers) {
    worker.postMessage({ kind: "pack", pack, epoch: training.epoch });
    feed(worker);
  }
}

function feed(worker) {
  const list = training.waiting.pop();
  if (list) worker.postMessage({ kind: "score", list });
}

function receive(worker, data) {
  if (data.epoch !== training.epoch) return;
  if (data.kind === "error") return fail();
  if (data.kind === "exam") {
    const rates = data.tables.map(([w, d, l]) => w / (w + d + l));
    state.history.push({ generation: data.generation, rates });
    state.history.sort((a, b) => a.generation - b.generation);
    return progress();
  }
  if (!training.scores) return;
  data.list.forEach((index, i) => (training.scores[index] = data.scores[i]));
  training.left -= data.list.length;
  if (training.left) return feed(worker);
  training.generation = dojo.update(training.scores);
  training.scores = null;
  finishGeneration();
}

function finishGeneration() {
  const g = training.generation;
  const time = performance.now();
  training.marks.push(time);
  if (training.marks.length > 12) training.marks.shift();
  if (training.marks.length > 2) {
    const span = (time - training.marks[0]) / 1000;
    state.rate = Math.round(((training.marks.length - 1) * 2 * PAIRS * MATCHES) / span / 10) * 10;
  }
  if (g % EXAM_EVERY === 0) {
    const weights = dojo.center();
    const latest = state.age.yours >= state.yours.length - 1;
    // dense at first, sparse later: at most a few dozen ages
    if (g <= 40 || g % 20 === 0) state.yours.push({ generation: g, weights });
    else state.yours[state.yours.length - 1] = { generation: g, weights };
    if (latest) state.age.yours = state.yours.length - 1;
    training.workers[g % training.workers.length].postMessage({ kind: "exam", epoch: training.epoch, generation: g, weights, matches: 40, offset: 5000 });
    ages();
    save();
  }
  progress();
  if (training.on) generation();
}

function train() {
  training.failed = false;
  if (training.on) {
    training.on = false;
  } else if (training.scores) {
    // stopped and resumed inside the same generation: it simply goes on
    training.on = true;
  } else {
    startWorkers();
    const saved = state.yours.at(-1);
    const seed = Math.floor(Math.random() * 2 ** 31);
    if (!training.generation && saved?.generation) {
      dojo.trainResume(saved.weights, seed, PAIRS, MATCHES, saved.generation);
      training.generation = saved.generation;
    } else if (!training.generation) {
      dojo.trainNew(seed, PAIRS, MATCHES);
      state.yours = [{ generation: 0, weights: dojo.center() }];
      state.history = [];
      state.age.yours = 0;
    }
    training.on = true;
    training.marks = [];
    generation();
  }
  if (training.on) {
    choose("robot", "yours");
    show("grid");
  }
  buttons();
  progress();
}

function restart() {
  training.failed = false;
  abandon();
  training.generation = 0;
  state.yours = [];
  state.history = [];
  try {
    localStorage.removeItem(SAVE);
  } catch {}
  choose("robot", "champion");
  show("match");
  buttons();
  progress();
}

const pack64 = (weights) => btoa(String.fromCharCode(...new Uint8Array(weights.buffer)));
const unpack64 = (value) => new Float32Array(Uint8Array.from(atob(value), (c) => c.charCodeAt(0)).buffer);

function save() {
  try {
    localStorage.setItem(SAVE, JSON.stringify({
      yours: state.yours.map((a) => [a.generation, pack64(a.weights)]),
      history: state.history,
    }));
  } catch {} // private mode or full storage: the robot just is not kept
}

function restore() {
  try {
    const saved = JSON.parse(localStorage.getItem(SAVE));
    const yours = saved.yours.map(([generation, value]) => ({ generation, weights: unpack64(value) }));
    if (!yours.length || yours.some((a) => a.weights.length !== dojo.params || !a.weights.every(Number.isFinite))) return;
    state.yours = yours;
    state.history = saved.history.filter((h) => h.rates?.length === 3);
    state.age.yours = yours.length - 1;
  } catch {}
}

// ---- page ----
function show(mode) {
  state.mode = mode;
  if (mode === "grid") newGrid();
  else resetScore();
  buttons();
  $("board").style.visibility = mode === "grid" ? "hidden" : "";
}

function choose(kind, value) {
  state[kind] = value;
  for (const b of document.querySelectorAll(`[data-${kind}]`))
    b.setAttribute("aria-pressed", String(b.dataset[kind] === String(value)));
  $("ring").dataset.manual = String(state.rival === 4);
  ages();
  $("name-b").textContent = state.rival === 4 ? t.you : t[`rival${state.rival}`].toLowerCase();
  $("rival-text").textContent = t.rivalText[state.rival];
  if (state.mode === "match") resetScore();
}

function ages() {
  const list = album();
  const slider = $("slider");
  slider.max = String(Math.max(0, list.length - 1));
  slider.value = String(state.age[state.robot]);
  const g = brain().generation;
  // the champion was trained natively with a larger class: 128 robots, 10 matches each
  const label = t.age(g, g * (state.robot === "champion" ? 1280 : 2 * PAIRS * MATCHES));
  $("age-text").textContent = label;
  slider.setAttribute("aria-label", t.ageTitle);
  slider.setAttribute("aria-valuetext", label);
}

function buttons() {
  const has = state.yours.length > 0;
  $("train").textContent = training.on ? t.stop : training.generation || has ? t.more : t.train;
  $("restart").hidden = training.on || !has;
  document.querySelector('[data-robot="yours"]').disabled = !has;
  $("see-grid").disabled = !training.generation && !training.on;
  $("see-grid").setAttribute("aria-pressed", String(state.mode === "grid"));
  $("see-match").setAttribute("aria-pressed", String(state.mode === "match"));
  $("pause").textContent = state.paused ? t.play : t.pause;
}

function progress() {
  $("progress").hidden = !state.yours.length;
  if ($("progress").hidden) return;
  const latest = state.history.at(-1);
  const g = training.generation || latest?.generation || 0;
  $("progress-text").textContent = training.failed
    ? t.trainFailed
    : latest
      ? t.progress(g, state.rate.toLocaleString(lang), Math.round(latest.rates[2] * 100))
      : t.progressWait(g);
  chart($("chart"), state.history, [t.rival0, t.rival1, t.rival2]);
}

function translate() {
  t = text[lang];
  document.documentElement.lang = lang === "pt" ? "pt-BR" : "en";
  document.title = t.page;
  for (const el of document.querySelectorAll("[data-t]")) el.textContent = t[el.dataset.t];
  $("language").textContent = t.language;
  $("language").lang = lang === "pt" ? "en" : "pt-BR";
  $("name-a").textContent = t.robot;
  $("ring").setAttribute("aria-label", t.ring);
  $("chart").setAttribute("aria-label", t.chart);
  $("download").textContent = t.download;
  $("status").textContent = "";
}

const spot = (e) => {
  const box = $("ring").getBoundingClientRect();
  return [((e.clientX - box.left) / box.width - 0.5) * 2 * VIEW, (0.5 - (e.clientY - box.top) / box.height) * 2 * VIEW];
};

function wire() {
  $("ring").addEventListener("pointerdown", (e) => {
    if (state.rival !== 4 || state.mode !== "match") return;
    $("ring").setPointerCapture(e.pointerId);
    target = spot(e);
  });
  $("ring").addEventListener("pointermove", (e) => target && (target = spot(e)));
  for (const name of ["pointerup", "pointercancel"]) $("ring").addEventListener(name, () => (target = undefined));
  addEventListener("keydown", (e) => {
    // the arrows drive only while no slider is in use
    if (state.rival !== 4 || state.mode !== "match" || !e.key.startsWith("Arrow") || e.target.matches?.("input")) return;
    e.preventDefault();
    keys.add(e.key);
  });
  addEventListener("keyup", (e) => keys.delete(e.key));
  addEventListener("blur", () => keys.clear());
  for (const b of document.querySelectorAll("[data-robot]")) b.onclick = () => choose("robot", b.dataset.robot);
  for (const b of document.querySelectorAll("[data-rival]"))
    b.onclick = () => {
      if (state.mode === "grid") show("match");
      choose("rival", Number(b.dataset.rival));
      if (state.rival === 4) $("ring").focus({ preventScroll: true });
    };
  $("slider").oninput = (e) => {
    state.age[state.robot] = Number(e.target.value);
    if (state.mode === "grid") show("match");
    ages();
    resetScore();
  };
  $("see-match").onclick = () => show("match");
  $("see-grid").onclick = () => show("grid");
  $("pause").onclick = () => {
    state.paused = !state.paused;
    buttons();
  };
  $("train").onclick = train;
  $("restart").onclick = restart;
  $("download").onclick = () => {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([dojo.header(brain().weights)], { type: "text/x-c" }));
    link.download = "brain.h";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
  };
  $("language").onclick = () => {
    lang = lang === "pt" ? "en" : "pt";
    translate();
    choose("rival", state.rival);
    buttons();
    progress();
  };
  addEventListener("resize", progress);
}

async function champion() {
  const response = await fetch("champion.bin");
  if (!response.ok) throw new Error(`champion.bin: HTTP ${response.status}`);
  const buffer = await response.arrayBuffer();
  const count = new DataView(buffer).getUint32(0, true);
  const size = 4 + 4 * dojo.params;
  return Array.from({ length: count }, (_, i) => ({
    generation: new DataView(buffer).getUint32(4 + i * size, true),
    weights: new Float32Array(buffer.slice(8 + i * size, 4 + (i + 1) * size)),
  }));
}

translate();
try {
  dojo = await load();
  state.champion = await champion();
  state.age.champion = state.champion.length - 1;
  restore();
  wire();
  choose("robot", "champion");
  choose("rival", 2);
  buttons();
  progress();
  document.fonts.ready.then(progress);
  requestAnimationFrame(frame);
} catch (error) {
  console.error(error);
  $("status").textContent = t.failed;
}
