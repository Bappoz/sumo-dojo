// Everything that is painted. Arena units are metres; the canvas shows a little floor around it.
const HALF = 1.1;
const BORDER = 0.2;
/** Half of what the canvas shows: the ring and a strip of floor to fall on. */
export const VIEW = 1.27;
const TOF = [[0.06, 0.06, 1.0472], [0.076, 0.04, 0.4363], [0.081, 0, 0], [0.076, -0.04, -0.4363], [0.06, -0.06, -1.0472]];
const RANGE = 1.6;
export const MINE = "#12894f";
export const THEIRS = "#ea4a2c";

export function fit(canvas) {
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  const box = canvas.getBoundingClientRect();
  const w = Math.round(box.width * ratio);
  const h = Math.round(box.height * ratio);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return { c: canvas.getContext("2d"), w, h, ratio };
}

let wood;
function plywood(size) {
  if (wood?.width === size) return wood;
  wood = document.createElement("canvas");
  wood.width = wood.height = size;
  const c = wood.getContext("2d");
  c.beginPath();
  c.rect(0, 0, size, size);
  c.clip();
  c.fillStyle = "#f1efe9";
  c.fillRect(0, 0, size, size);
  const edge = (BORDER / (2 * HALF)) * size;
  c.fillStyle = "#191917";
  c.fillRect(edge, edge, size - 2 * edge, size - 2 * edge);
  // brushed paint: faint strokes, always the same
  let seed = 11;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  for (let i = 0; i < 700; i++) {
    c.strokeStyle = random() < 0.6 ? "#ffffff0b" : "#00000009";
    c.lineWidth = 1 + random() * 2;
    const x = random() * size, y = random() * size, l = 40 + random() * 220;
    c.beginPath();
    c.moveTo(x, y);
    c.lineTo(x + l, y + (random() - 0.5) * 6);
    c.stroke();
  }
  // two sheets of plywood
  c.fillStyle = "#0000004d";
  c.fillRect(size / 2 - 1, 0, 2, size);
  return wood;
}

function robot(c, x, y, yaw, color, scale = 1) {
  c.save();
  c.translate(x, y);
  c.rotate(yaw);
  c.scale(scale, scale);
  const box = (bx, by, w, h, fill) => {
    c.fillStyle = fill;
    c.fillRect(bx, by, w, h);
  };
  box(-0.105, -0.106, 0.21, 0.212, "#0000003d");
  for (const wx of [-0.0425, 0.0425]) for (const wy of [-0.0845, 0.0845]) {
    box(wx - 0.0275, wy - 0.013, 0.055, 0.026, "#050505");
    for (let i = -2; i < 3; i++) box(wx + i * 0.011 - 0.002, wy - 0.013, 0.004, 0.026, "#4c4c48");
  }
  box(-0.1, -0.07, 0.165, 0.14, color);
  // steel ramp
  c.fillStyle = "#b9bec4";
  c.beginPath();
  c.moveTo(0.06, -0.064);
  c.lineTo(0.1, -0.078);
  c.lineTo(0.1, 0.078);
  c.lineTo(0.06, 0.064);
  c.fill();
  box(0.094, -0.078, 0.006, 0.156, "#eef1f3");
  // board, drivers and battery
  box(-0.05, -0.05, 0.095, 0.1, "#0000004d");
  box(-0.04, -0.042, 0.03, 0.03, "#d8d3c4");
  box(-0.04, 0.012, 0.03, 0.03, "#d8d3c4");
  box(0.0, -0.018, 0.034, 0.036, "#161613");
  box(-0.09, -0.045, 0.03, 0.09, "#2a4fb8");
  c.restore();
}

/** One match. `now` and `before` are views from the engine; `blend` goes from 0 to 1 between them. */
export function match(canvas, before, now, blend, options) {
  const { c, w } = fit(canvas);
  c.setTransform(1, 0, 0, 1, 0, 0);
  const k = w / (2 * VIEW);
  const size = Math.round(2 * HALF * k);
  const start = Math.round((w - size) / 2);
  c.clearRect(0, 0, w, w);
  // the ring stands 5 cm above the floor
  c.fillStyle = "#5c4a3340";
  c.fillRect(start + 0.02 * k, start + 0.03 * k, size + 0.03 * k, size + 0.045 * k);
  c.fillStyle = "#8d6b45";
  c.fillRect(start, start, size, size + 0.03 * k);
  c.drawImage(plywood(size), start, start);
  c.setTransform(k, 0, 0, -k, w / 2, w / 2);
  for (const track of options.tracks) {
    c.strokeStyle = "#8b877a55";
    c.lineWidth = 0.02;
    c.beginPath();
    track.forEach(([x, y], i) => (i ? c.lineTo(x, y) : c.moveTo(x, y)));
    c.stroke();
  }
  const at = (i) => {
    const o = 3 + i * 16;
    const mix = (j) => before[o + j] + (now[o + j] - before[o + j]) * blend;
    let turn = now[o + 2] - before[o + 2];
    turn = Math.atan2(Math.sin(turn), Math.cos(turn));
    return [mix(0), mix(1), before[o + 2] + turn * blend];
  };
  if (options.sensors) {
    const [x, y, yaw] = at(0);
    TOF.forEach(([mx, my, angle], i) => {
      const d = now[3 + 8 + i];
      const seen = d < RANGE - 0.01;
      const sx = x + mx * Math.cos(yaw) - my * Math.sin(yaw);
      const sy = y + mx * Math.sin(yaw) + my * Math.cos(yaw);
      const light = c.createRadialGradient(sx, sy, 0, sx, sy, d);
      light.addColorStop(0, seen ? "#7dffb899" : "#ffffff2e");
      light.addColorStop(1, seen ? "#7dffb833" : "#ffffff00");
      c.fillStyle = light;
      c.beginPath();
      c.moveTo(sx, sy);
      c.arc(sx, sy, d, yaw + angle - 0.2, yaw + angle + 0.2);
      c.fill();
    });
  }
  const order = options.fallen === 0 ? [1, 0] : [0, 1];
  // whoever falls goes under the other one
  for (const i of order.reverse()) {
    const fall = options.fallen === i ? options.fall : 0;
    c.globalAlpha = 1 - fall;
    robot(c, ...at(i), i ? THEIRS : MINE, 1 - 0.35 * fall);
    c.globalAlpha = 1;
  }
  if (!Number.isNaN(now[1]) && options.fall === 0) {
    c.strokeStyle = "#fff6c9";
    c.lineWidth = 0.008;
    for (let i = 0; i < 5; i++) {
      const a = i * 1.257 + now[0] * 9;
      c.beginPath();
      c.moveTo(now[1] + 0.02 * Math.cos(a), now[2] + 0.02 * Math.sin(a));
      c.lineTo(now[1] + 0.05 * Math.cos(a), now[2] + 0.05 * Math.sin(a));
      c.stroke();
    }
  }
  if (options.target) {
    c.strokeStyle = "#fff";
    c.lineWidth = 0.01;
    c.beginPath();
    c.arc(...options.target, 0.05, 0, 7);
    c.stroke();
  }
}

/** The whole generation, one small ring each. */
export function grid(canvas, cells, count) {
  const { c, w } = fit(canvas);
  c.setTransform(1, 0, 0, 1, 0, 0);
  c.fillStyle = "#dedbd2";
  c.fillRect(0, 0, w, w);
  const side = Math.ceil(Math.sqrt(count));
  const size = w / side;
  const k = (size * 0.92) / (2 * HALF);
  for (let i = 0; i < count; i++) {
    const [ax, ay, aw, bx, by, bw, outcome] = cells.subarray(i * 7, i * 7 + 7);
    c.setTransform(k, 0, 0, -k, ((i % side) + 0.5) * size, (Math.floor(i / side) + 0.5) * size);
    c.fillStyle = outcome === 1 ? "#12894f" : outcome === 2 ? "#ea4a2c" : outcome === 3 ? "#8a8678" : "#f1efe9";
    c.fillRect(-HALF, -HALF, 2 * HALF, 2 * HALF);
    c.fillStyle = "#191917";
    c.fillRect(BORDER - HALF, BORDER - HALF, 2 * (HALF - BORDER), 2 * (HALF - BORDER));
    for (const [x, y, yaw, color] of [[bx, by, bw, THEIRS], [ax, ay, aw, "#27b56d"]]) {
      c.save();
      c.translate(x, y);
      c.rotate(yaw);
      c.fillStyle = color;
      c.fillRect(-0.13, -0.11, 0.26, 0.22);
      c.fillStyle = "#fff";
      c.fillRect(0.08, -0.11, 0.05, 0.22);
      c.restore();
    }
  }
}

/** Share of exam matches won against each script. */
export function chart(canvas, history, names) {
  const { c, w, h, ratio } = fit(canvas);
  c.setTransform(ratio, 0, 0, ratio, 0, 0);
  const W = w / ratio, H = h / ratio;
  c.clearRect(0, 0, W, H);
  c.font = "600 14px Archivo, sans-serif";
  const right = 104, left = 38, top = 10, bottom = 24;
  const last = Math.max(20, history.at(-1)?.generation ?? 20);
  const x = (g) => left + (g / last) * (W - left - right);
  const y = (v) => top + (1 - v) * (H - top - bottom);
  c.fillStyle = "#4f4b41";
  c.strokeStyle = "#a9a597";
  c.lineWidth = 1;
  for (const v of [0, 0.5, 1]) {
    c.beginPath();
    c.moveTo(left, y(v));
    c.lineTo(W - right, y(v));
    c.stroke();
    c.textAlign = "right";
    c.fillText(`${v * 100}%`, left - 6, y(v) + 5);
  }
  c.textAlign = "right";
  c.fillText(String(last), W - right, H - 6);
  c.textAlign = "left";
  c.fillText("0", left, H - 6);
  if (!history.length) return;
  const colors = ["#6b675c", "#2a4fb8", "#c8371b"];
  const ends = [0, 1, 2].map((s) => ({ s, at: y(history.at(-1).rates[s]) })).sort((a, b) => a.at - b.at);
  // labels never sit on top of each other
  ends.forEach((e, i) => (e.at = Math.max(e.at, i ? ends[i - 1].at + 17 : top + 4)));
  for (const { s, at } of ends) {
    c.strokeStyle = c.fillStyle = colors[s];
    c.lineWidth = s === 2 ? 3 : 2;
    c.beginPath();
    history.forEach((p, i) => c[i ? "lineTo" : "moveTo"](x(p.generation), y(p.rates[s])));
    c.stroke();
    c.fillText(names[s], W - right + 8, at + 5);
  }
}
