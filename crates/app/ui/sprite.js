// O que todos os desenhos em pixel usam: tintas, carimbos e o ritmo dos gestos.
const blink = (f) => f % 38 < 2;
// Escolhe um valor da lista conforme o tempo, `hold` quadros em cada um.
const beat = (f, hold, ...values) => values[Math.floor(f / hold) % values.length];

// Um desenho em letras vira imagem uma vez só; depois é só carimbar.
const stamps = new Map();
function stamp(c, ink, rows, x, y) {
  let sheet = stamps.get(rows);
  if (!sheet) {
    sheet = document.createElement("canvas");
    sheet.width = Math.max(...rows.map((row) => row.length)); sheet.height = rows.length;
    const s = sheet.getContext("2d");
    rows.forEach((row, j) => [...row].forEach((k, i) => { if (k !== ".") { s.fillStyle = ink[k]; s.fillRect(i, j, 1, 1); } }));
    stamps.set(rows, sheet);
  }
  c.drawImage(sheet, x, y);
}
const fill = (c, colour, x, y, w = 1, h = 1) => { c.fillStyle = colour; c.fillRect(x, y, w, h); };

// O joão-de-barro em pixels e as poses que ele divide com o broto e o Claude.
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
const POSES = {
  idle: (f) => ({ shut: blink(f), hx: f % 96 > 78 ? -1 : 0, by: f % 24 < 12 ? 0 : 1 }),
  listening: (f) => ({ shut: blink(f), hx: 1, hy: beat(f, 3, 0, -1, -1, 0, 0, -1) }),
  thinking: (f) => ({ shut: f % 30 < 22, hx: -1, hy: -1, dots: Math.floor(f / 5) % 4 }),
  talking: (f) => ({ shut: blink(f), hy: f % 6 < 3 ? 0 : 1, open: f % 6 < 3 }),
  acting: (f) => ({ step: 1 + (Math.floor(f / 2) % 2), by: Math.floor(f / 2) % 2, clay: true }),
  waiting: (f) => ({ shut: blink(f), ...(f % 26 < 8 ? { wing: f % 4 < 2, jump: f % 4 < 2 ? 1 : 0 } : {}) }),
  done: (f, age) => (age < 22 ? { wing: age % 6 < 3, jump: [0, 1, 2, 3, 2, 1][age % 6] } : POSES.idle(f)),
  trouble: (f) => ({ shut: true, hy: 1, hx: f % 40 < 3 ? 1 : 0, by: 1 }),
};
const poseOf = (pose, f, age) => (POSES[pose] || POSES.idle)(f, age);

const BIRD_W = 22, BIRD_H = 18;
function drawBird(c, pose, f, age) {
  const { hx = 0, hy = 0, by = 0, shut, wing, jump = 0, step = 0, clay, dots = 0, open } = poseOf(pose, f, age);
  const x = 2, y = 4 - jump;
  blit(c, LEGS[step], x + 6, y + 11);
  blit(c, TORSO, x, y + 4 + by);
  if (wing) blit(c, WING_UP, x + 2, y + 2); else blit(c, WING, x + 3, y + 6 + by);
  const headX = x + 8 + hx, headY = y + hy + (by && pose !== "acting" ? 1 : 0);
  // Pescoço: liga a cabeça ao corpo quando ele se estica.
  for (let ny = headY + 4; ny < y + 5 + by; ny++) { dot(c, "B", headX + 1, ny, 4); dot(c, "C", headX + 4, ny, 3); }
  blit(c, HEAD, headX, headY, shut ? { K: "D" } : {});
  if (open) { dot(c, "P", headX + 6, headY + 3); dot(c, "K", headX + 6, headY + 2); dot(c, "P", headX + 7, headY + 1); }
  if (clay) { dot(c, "M", headX + 8, headY + 1, 2, 3); dot(c, "M", headX + 7, headY + 3); dot(c, "L", headX + 8, headY + 1); }
  for (let i = 0; i < dots; i++) dot(c, "W", 16 + i * 2, 2);
}
