// O joão-de-barro em pixels, suas poses e o ninho que ele constrói.
const INK = { B: "#d97757", D: "#b5532f", C: "#f4dfc8", K: "#1a1512", P: "#efc19a", L: "#c98d66", M: "#8f5638", W: "#faf9f5" };
const HEAD = ["..BBBB..", ".BBCCCB.", ".BBBKBPP", ".BBBBCC."];
const TORSO = [
  "D.......BBBBCCC", "DD....BBBBBBCCC", ".DDBBBBBBBBBCCC", "..DBBBBBBBBBCCC",
  "...BBBBBBBBCCC.", "....BBBBBBCCC..", "......BBBBCC...",
];
const WING = ["DDDDD.", "DDDDDD", ".DDDD."];
const WING_UP = ["D.....", "DD....", "DDDD..", ".DDDDD"];
const LEGS = [["L..L", "L..L", "LL.LL"], ["L...L", ".L.L.", ".LLLL"], [".L.L", "L...", "LL.LL"]];

function blit(c, rows, x, y, swap = {}) {
  rows.forEach((row, j) => [...row].forEach((k, i) => {
    if (k === ".") return;
    c.fillStyle = INK[swap[k] || k];
    c.fillRect(x + i, y + j, 1, 1);
  }));
}
const dot = (c, k, x, y, w = 1, h = 1) => { c.fillStyle = INK[k]; c.fillRect(x, y, w, h); };

// Cada pose devolve deslocamentos para um instante `f` (quadros a 12 por segundo).
const blink = (f) => f % 38 < 2;
const POSES = {
  idle: (f) => ({ shut: blink(f), hx: f % 96 > 78 ? -1 : 0, by: f % 24 < 12 ? 0 : 1 }),
  listening: (f) => ({ shut: blink(f), hx: 1, hy: [0, -1, -1, 0, 0, -1][Math.floor(f / 3) % 6] }),
  thinking: (f) => ({ shut: f % 30 < 22, hx: -1, hy: -1, dots: Math.floor(f / 5) % 4 }),
  talking: (f) => ({ shut: blink(f), hy: f % 6 < 3 ? 0 : 1, open: f % 6 < 3 }),
  acting: (f) => ({ step: 1 + (Math.floor(f / 2) % 2), by: Math.floor(f / 2) % 2, clay: true }),
  verifying: (f) => ({ hx: 1, hy: f % 14 < 7 ? 1 : 0, shut: blink(f) }),
  waiting: (f) => ({ shut: blink(f), ...(f % 26 < 8 ? { wing: f % 4 < 2, jump: f % 4 < 2 ? 1 : 0 } : {}) }),
  done: (f, age) => (age < 22 ? { wing: age % 6 < 3, jump: [0, 1, 2, 3, 2, 1][age % 6] } : POSES.idle(f)),
  trouble: (f) => ({ shut: true, hy: 1, hx: f % 40 < 3 ? 1 : 0, by: 1 }),
  still: () => ({}),
};

const BIRD_W = 22, BIRD_H = 18;
function drawBird(c, pose, f, age, ox = 0, oy = 0) {
  const { hx = 0, hy = 0, by = 0, shut, wing, jump = 0, step = 0, clay, dots = 0, open } = (POSES[pose] || POSES.idle)(f, age);
  const x = ox + 2, y = oy + 4 - jump;
  blit(c, LEGS[step], x + 6, y + 11);
  blit(c, TORSO, x, y + 4 + by);
  if (wing) blit(c, WING_UP, x + 2, y + 2); else blit(c, WING, x + 3, y + 6 + by);
  const headX = x + 8 + hx, headY = y + hy + (by && pose !== "acting" ? 1 : 0);
  // Pescoço: liga a cabeça ao corpo quando ele se estica.
  for (let ny = headY + 4; ny < y + 5 + by; ny++) { dot(c, "B", headX + 1, ny, 4); dot(c, "C", headX + 4, ny, 3); }
  blit(c, HEAD, headX, headY, shut ? { K: "D" } : {});
  if (open) { dot(c, "P", headX + 6, headY + 3); dot(c, "K", headX + 6, headY + 2); dot(c, "P", headX + 7, headY + 1); }
  if (clay) { dot(c, "M", headX + 8, headY + 1, 2, 3); dot(c, "M", headX + 7, headY + 3); dot(c, "L", headX + 8, headY + 1); }
  for (let i = 0; i < dots; i++) dot(c, "W", ox + 16 + i * 2, oy + 2);
}

// Ninho em blocos: `level` de 0 a 4 camadas, com fração para a construção.
const NEST = { w: 30, h: 34, top: 17, base: 33 };
const TONES = [["#9a5334", "#a65c3a"], ["#b5673f", "#bf7048"], ["#c97a51", "#d2855b"], ["#b96b43", "#c4754c"]];
function drawNest(c, level, f, age, pose = "idle") {
  c.clearRect(0, 0, NEST.w, NEST.h);
  const rows = NEST.base - NEST.top, shown = Math.round((rows * Math.min(level, 4)) / 4);
  const half = (y) => Math.round(13 * Math.sqrt(Math.max(0, 1 - ((y - 27) / 10.500) ** 2)));
  for (let r = 0; r < rows; r++) {
    const y = NEST.base - 1 - r, w = half(y), built = r < shown;
    for (let x = 15 - w; x < 15 + w; x++) {
      const rim = x === 15 - w || x === 14 + w || r === rows - 1;
      if (!built) { if (rim && (x + y) % 2 === 0) { c.fillStyle = "rgba(180,150,125,.55)"; c.fillRect(x, y, 1, 1); } continue; }
      const tone = TONES[Math.min(3, Math.floor((r * 4) / rows))];
      c.fillStyle = tone[(x * 7 + y * 13 + ((x * y) % 5)) % 6 === 0 ? 1 : 0];
      c.fillRect(x, y, 1, 1);
    }
  }
  const arch = [3, 4, 5, 5, 5, 5, 5, 5, 5, 5];
  arch.forEach((w, i) => {
    const y = NEST.base - 10 + i;
    if (NEST.base - y > shown) return;
    c.fillStyle = "#2a1a13"; c.fillRect(20 - w, y, w * 2 - 1, 1);
    c.fillStyle = "#7a4129"; if (i > 1) c.fillRect(20 + (i < 4 ? 1 : 0), y, 1, 1);
  });
  c.fillStyle = "#7d654e"; c.fillRect(0, NEST.base, NEST.w, 1);
  drawMascot(c, level < 4 && age < level * 14 ? "acting" : pose, f, age, 4, NEST.base - shown - 18);
}

// Um relógio só para todos os desenhos em pixel.
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
let frame = 0;
function paint() {
  frame++;
  for (const el of document.querySelectorAll("canvas[data-pose], canvas[data-nest]")) {
    const key = el.dataset.pose + el.dataset.nest;
    if (el.key !== key) { el.key = key; el.since = frame; }
    const c = el.getContext("2d"), age = still ? 999 : frame - el.since, f = still ? 5 : frame;
    if (el.dataset.nest) {
      if (el.width !== NEST.w) { el.width = NEST.w; el.height = NEST.h; }
      drawNest(c, Math.min(+el.dataset.nest, age / 14), f, age, el.dataset.pose);
    } else {
      // A imagem do usuário pede uma tela mais fina que a dos pixels.
      const fine = chosen === "minha" && own.image ? 12 : 1;
      if (el.width !== BIRD_W * fine) { el.width = BIRD_W * fine; el.height = BIRD_H * fine; }
      c.clearRect(0, 0, el.width, el.height);
      if (fine > 1) drawOwn(c, el.dataset.pose, f, age, 0, 0, el.width, el.height);
      else drawMascot(c, el.dataset.pose, f, age);
    }
  }
}
const birdTag = (pose, size) => `<canvas class="px" data-pose="${pose}" style="width:${BIRD_W * size}px;height:${BIRD_H * size}px" aria-hidden="true"></canvas>`;
