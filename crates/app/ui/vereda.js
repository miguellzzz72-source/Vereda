// O tamanduá-mirim do Vereda. Senta quando está à toa, ergue o focinho para ouvir, segue uma
// trilha de formigas enquanto trabalha e abre os braços para perguntar ou comemorar.
const FUR = { L: "#f0b469", T: "#dd9b54", S: "#c5843f", E: "#b9763a", V: "#5a3324", K: "#0c0806", P: "#ee7f8b" };

const TAIL = [
  ".....LLLL..", "....LLLLLL.", "...LLLLLLL.", "..LLLLLLLL.", ".LLLLLLLLL.", ".LLLLLLLL..", "LLLLLLLLL..",
  "LLLLLLLL...", "LLLLLLL....", "LLLLLLL....", "LLLLLL.....", "LLLLLT.....", "LLLLTT.....", ".LLTTT.....",
  ".LTTTT.....", ".TTTTTS....", "..TTTTS....", "...TTSS....", ".....SS....",
];
const SITTING = [
  ".....VVVV.......", "....VVVVVV......", "...VVVVVVV......", "..VVVVVVVVV.....", "..VVVVVVVVVV....",
  ".VVVVTTTTVVV....", ".VVVTTTTTTVV....", ".VVTTTTTTTTV.TT.", ".VTTTTTLLLT.TTT.", ".VTTTTT.LLL.TTTT",
  "VTTTTTT.LLL.TTTT", "VTTTTTT.LLL.TTTT",
];
// O olho é desenhado à parte, para piscar.
const NOSE_DOWN = [
  "...TTT..........", "...TET..........", "...TETLLLL......", "..TTLLLLLLLL....", "TTTTLLLLLLLLL...",
  ".TTTLLLLLLLLLL..", ".TTTTLLLLLLLLL..", "..TTTLLLLLLLLLT.", "..TTTTLLLLLLLLT.", "...TTTT...LLLLTT",
  "....TTT.....TTTT", "....TT.......TKK", ".....T.......TKK",
];
const NOSE_UP = [
  "................KK", "...........LLLLTKK", "...TTT..LLLLLLTT..", "...TETTLLLLLLLT...", "...TETLLLLLLLT....",
  "....TLLLLLLLL.....", ".TTTTLLLLLLT......", "TTTTTTLLLLLT......", ".TTTTTTLLLT.......", "...TTTTTTT........",
  "...TTTTTT.........", "....TTTT..........", "......TT..........",
];
const TAIL_LOW = [
  "....LLLL...", "...LLLLLL..", "..LLLLLLLL.", ".LLLLLLLLL.", ".LLLLLLLL..", "LLLLLLLL...", "LLLLLLL....", "LLLLLLT....",
  "LLLLLTT....", "LLLLTTT....", ".LLLTTT....", ".LLTTTTT...", "..LTTTTTTT.", "...TTTTTTTT", "....TTTTTTT", "......TTT..",
];
const WALKING = [
  ".......VVVVV......", "....TTVVVVVVVT....", "..TTVVVVVVVVVVT...", ".TTVVVVVVVVVVVVT..", "TTTVVVVVVVVVVVVVT.", "TTVVVVVVVVVVVVVVT.",
  "TTVVVVVVTTTTVVVVT.", "TTVVVVTTTTTTTTVVT.", "TTVVVTTTTTTTTTTTT.", "TTVTTTTTTTTTTTTTT.", ".TTTTTTTTTTTTTTTT.",
];
const STANDING = [
  "........TTT.............", "........TETLLLL.........", "........TTLLLLLLLL......", ".......TTLLLLLLLLLLL....", ".......TTLLLLLLLLLLLLLKK",
  ".......TTTLLLLLLLLLLTTKK", ".......TTTTLLLLLL.......", "........TTTTTTTT........", ".......VTTTTTTTTV.......", "......VVTTTTTTTTVV......",
  "......VVVTTLLTTVVV......", "......VVVTLLLLTVVV......", ".......VVVLLLLVVV.......", ".......VVTLLLLTVV.......", ".......VTTLLLLTTV.......",
  "L......TTTLLLLTTT.......", "LL.....TTTTLLTTTT.......", "LLL....TTTTTTTTTT.......", "LLLT...TTTT..TTTT.......", ".LLTTTTTTT....TTTT......", "..TTTTTTTT....TTTT......",
];
const ARMS = [".LL...................LL.", ".TLL.................LLT.", ".TTTTT.............TTTTT.", "..TTTTTT.........TTTTTT..", "...TTTTT.........TTTTT..."];

const TONGUE = [0, 1, 2, 3, 3, 2, 3, 2, 1, 0];
const ANTEATER = {
  idle: (f) => ({ shut: blink(f), sway: beat(f, 7, 0, 0, 0, 1, 2, 1), ear: f % 130 > 126, lick: TONGUE[(f % 190) - 170] || 0 }),
  listening: (f) => ({ up: true, shut: blink(f), hy: beat(f, 3, 0, 0, -1, 0, -1, 0), sway: beat(f, 4, 0, 1, 2, 1) }),
  // Fareja o chão antes de escolher o caminho.
  thinking: (f) => ({ shut: blink(f), hy: beat(f, 3, 0, 1, 2, 1, 2, 1, 0, 0), hx: beat(f, 12, 0, 1), sway: beat(f, 4, 0, 1, 2, 1) }),
  talking: (f) => ({ shut: blink(f), hy: beat(f, 3, 0, -1), sway: beat(f, 5, 0, 1, 1) }),
  acting: (f) => ({ walk: true, step: Math.floor(f / 2) % 4, hy: beat(f, 4, 0, 1), sway: beat(f, 4, 0, 1), lick: TONGUE[(f % 32) - 20] || 0, ants: Math.floor(f / 2) % 14 }),
  waiting: (f) => ({ stand: true, shut: blink(f), wave: beat(f, 5, 0, 0, -1, -1) }),
  done: (f, age) => age < 30 ? { stand: true, happy: true, wave: beat(age, 2, 0, -2), jump: beat(age, 1, 0, 2, 3, 3, 2, 0) } : { ...ANTEATER.idle(f), happy: age < 60 },
  trouble: (f) => ({ shut: true, hy: 3, sway: -1, ear: f % 50 < 3 }),
};

// O acessório do modo: óculos para programar, gravata para vender, balão para conversar.
const WORN = { frame: "#17120e", lens: "#9fd8ef", tie: "#c0392b", knot: "#e8604c", bubble: "#fbf0e0" };
const speech = (c, x, y, ink) => { if (mode !== "talk") return; fill(c, WORN.bubble, x, y, 7, 5); fill(c, WORN.bubble, x + 1, y + 5, 2); for (const i of [1, 3, 5]) fill(c, ink, x + i, y + 2); };
const tie = (c, x, y) => { if (mode !== "sales") return; fill(c, WORN.tie, x, y, 4, 2); fill(c, WORN.knot, x + 1, y, 2); fill(c, WORN.tie, x + 1, y + 2, 2, 4); };
function glasses(c, x, y) {
  if (mode !== "code") return;
  fill(c, WORN.lens, x, y, 2, 2);
  for (const [a, b, w, h] of [[-1, -1, 4, 1], [-1, 2, 4, 1], [-1, 0, 1, 2], [2, 0, 1, 2], [-5, -1, 4, 1]]) fill(c, WORN.frame, x + a, y + b, w, h);
}
function eye(c, x, y, { shut, happy }) {
  glasses(c, x, y);
  if (happy) { fill(c, FUR.K, x - 1, y + 1); fill(c, FUR.K, x, y, 2); fill(c, FUR.K, x + 2, y + 1); }
  else if (shut) fill(c, FUR.S, x, y + 1, 2);
  else if (mode === "code") fill(c, FUR.K, x + 1, y);
  else fill(c, FUR.K, x, y, 2, 2);
}
// A ponta da cauda balança; a base fica presa ao corpo.
function brush(c, rows, x, y, sway) {
  rows.forEach((row, j) => stamp(c, FUR, TAIL_ROWS.get(rows)[j], x + Math.round(sway * Math.max(0, 1 - j / 10)), y + j));
}
const TAIL_ROWS = new Map([TAIL, TAIL_LOW].map((rows) => [rows, rows.map((row) => [row])]));

function muzzle(c, x, y, look) {
  const { hx = 0, hy = 0, lick = 0, ear } = look;
  const left = x + hx, top = y + hy;
  if (lick) for (let i = 0; i < lick; i++) fill(c, FUR.P, left + 15 + Math.floor((i + 1) / 2), top + 13 + i);
  stamp(c, FUR, NOSE_DOWN, left, top);
  if (ear) fill(c, FUR.T, left + 2, top + 1);
  eye(c, left + 7, top + 4, look);
  tie(c, left + 2, top + 11);
}
// Pernas de trás e da frente em passos opostos; as do outro lado, mais escuras.
function legs(c, y, step) {
  const swing = [2, 0, -2, 0];
  for (const [hip, phase, colour] of [[13, 2, FUR.S], [22, 0, FUR.S], [9, 0, FUR.T], [19, 2, FUR.T]]) {
    const p = (step + phase) % 4, lifted = p === 3 ? 1 : 0;
    for (let i = 0; i < 6 - lifted; i++) fill(c, colour, hip + Math.round((swing[p] * i) / 5), y + i, 3);
    fill(c, colour, hip + swing[p] + 3, y + 5 - lifted);
  }
}
function drawAnteater(c, look) {
  const { sway = 0, jump = 0, wave = 0, step = 0 } = look;
  if (look.stand) {
    const y = 4 - jump;
    stamp(c, FUR, ARMS, 5, y + 7 + wave);
    stamp(c, FUR, STANDING, 5, y);
    tie(c, 5 + 10, y + 8);
    return eye(c, 5 + 12, y + 3, look);
  }
  if (look.walk) {
    legs(c, 19, step);
    brush(c, TAIL_LOW, 0, 4, sway);
    stamp(c, FUR, WALKING, 8, 9);
    return muzzle(c, 20, 6, look);
  }
  brush(c, TAIL, 1, 6, sway);
  stamp(c, FUR, SITTING, 8, 13);
  speech(c, 29, 0, FUR.V);
  if (!look.up) return muzzle(c, 14, 7, look);
  stamp(c, FUR, NOSE_UP, 14, 5 + (look.hy || 0));
  eye(c, 14 + 8, 5 + 4 + (look.hy || 0), look);
  tie(c, 14 + 5, 5 + 11);
}
// Por cima da ilha, as formigas vão na frente e ele vai atrás.
function drawOnTrail(c, look) {
  drawAnteater(c, look);
  if (look.ants !== undefined) for (let i = 0; i < 3; i++) fill(c, FUR.E, 38 + ((i * 5 + look.ants) % 14), 24 - ((i + look.ants) % 2));
}
const anteater = {
  w: 36, h: 25, look: (pose, f, age) => (ANTEATER[pose] || ANTEATER.idle)(f, age), draw: drawAnteater,
  big: { w: 52, h: 25, body: 32, unit: 2, sinks: 1, roams: true, draw: drawOnTrail },
};
