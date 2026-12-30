// O robô do tema Codex. Dentro da ilha é pequeno e fica em pé; em cima dela é grande, lê num
// tablet enquanto pensa, digita num notebook enquanto age e pula quando termina.
const STEEL = {
  K: "#0a1030", N: "#14245f", n: "#173387", D: "#1f49c9", B: "#2f62ee", b: "#4a7cf7", L: "#7ea2fb", W: "#c3d2ff", P: "#7a52d8", w: "#ffffff",
  G: "#6fead2", // A luz do visor.
};
const ROBOT_HEAD = [
  ".................KKKKK", "..............KKKWWWWbK", ".............KLWWWWWLbBK.KKKKK", "............KWWWWLLLbbbNKLWLLDK",
  "...........KWWWWLLLLbbbbWWLLLbBK", "..........KWWWWLLLbbbbbLLLLbbbbnK", "..........KWWLLLLbbbbBLLbbbbbbbBK", "........KKNLLLLbbbbbbbbbbbbbbbbBK",
  "......KKWWWLLbbbbbbbbbbbbbbbbbBBNKK", ".....KNWWWLLLbbbbbbbbbbbbbbbBBbLLLnK", "....KLWWWLLLbbbbbbbbbbbbbbbBBbLbbbbDK",
  "...KNWWLLbbbbbbbbbbbbbbbbbBBBbbbbbbbK", "...KPLLLbbbbKKKKKKKKKKKKKKKKKKbbbbbbBK", "...KLLLbbbbKnnnnnnnnnnnnnnnnnnKbbbbbBK",
  "..KDLbbbbbKNNNNNNNNNNNNNNNNNNNNKbbbBDK", "..KLLbbbbbKNNNNNNNNNNNNNNNNNNNNKbbbBDK", "..KLbbbbbbKNNNNNNNNNNNNNNNNNNNNKbbBBDK",
  "..KPBbbbbbKNNNNNNNNNNNNNNNNNNNNKbBDDK", "..KPbBbbbBKNNNNNNNNNNNNNNNNNNNNKBBDDK", "..KPLbbBBBKNNNNNNNNNNNNNNNNNNNNKBBDK",
  "...KPPbbbbKNNNNNNNNNNNNNNNNNNNNKBDK", "....KnbbbbKNNNNNNNNNNNNNNNNNNNNKBDK", "....KLLbbbKNNNNNNNNNNNNNNNNNNNNKBDK", "....KLbbbbKNNNNNNNNNNNNNNNNNNNNKDnK",
  "....KPPBbbbKNNNNNNNNNNNNNNNNNNKBDK", ".....KPbBbBbKKKKKKKKKKKKKKKKKKBDK", "......KNNbBBBBbbbbbbbbBBBBBDDDDK", ".......KKKKKKKKKKKKKKKKKKKKKKKK",
];
const ROBOT_STAND = [
  ".......KKKKNnnNNNnnnNNNNnnNNKKK", "........KNnnKNnnDDDDnnnnnKnnNK", "........KDBDNNbbbbbbbbbbBNnDDNK", "......KKLbBnDLLbLLbbbbbbbbNDDDK",
  "......KLLbDNbLbbLWLbbbbbbbnnBbDK", ".....KDLbbNKbbbbbLWbbLLLbbnNBbbK", ".....KLbbBNKbbbbLWbbLWWLbbnNBbbbK", "....KbbbbBNKbbbbLbbbbbbbbBnNDbbbK",
  "....KbbbbDKKBbbbbbbbbbbbbBnKnbbbnK", "....KDbbbNKKDBbbbbbbbbbBBDnKnDbbnK", "....KNDDDK..KDDBBBBBBBBDDDKKKDDDK", ".....KNnNK..KKnDDDDDnnnnNK...KNNK",
  "......KKK...KKKKKKKKKKKKKK....KK", "............KDnNK....KKKDNK", "...........KNDDDDK..KDDDDNKK", "...........KLLbbBK..KBbbbnKK",
  "..........KKLLbbBK..KbLbbBNK", "..........KKBBbbBK..KBbbBBNK", "...........KKKKKKK...KKKKKKK",
];
const ROBOT_JUMP = [
  "..KKKK.KK........................KKKK", ".KLLLLKNK......................KKNLLLK", "KbLLLLbDbKKKKKKKKKKKKKKKKKKKKKKDbLLLLbK",
  "KbbbbbbnbBDDNDBBBBBBBBBBBnNDDBBnbbbbbbK", "KBbbbbBnDDDnnLLLbbbbbbbbbBNnDDDnBbbbbDK", "KnDBBBnNnnnKbLLbLWLbbbbbbbBNnnnnDDBBDnK",
  ".KnnnnKKKKKNbbbbbLWLbLLLbbBnNKKKKNNNKK", "..KKKK.....KbbbbbWWLLwwWbbBnK....KKK", "...........KbbbbLWbbbbbbbbBnK", "...........KBbbbbbbbbbbbbBBnK",
  "...........KBBBbbbbbbbbBBBDK", "...........KnBBBBBBBBBBBBBDK", "............KnBBBBBBBBBBBnK", "...........KnNNNNNNNNNNNNNK",
  "..........KDDDnNNNnNNNNNNDnK", ".........KnLbDDnNKKKKKnDDDBK", ".........KBbbbDnKK...KDDBbbnK", ".........KDBbbBnK....KnDBLLBK",
  ".........KnBBBBnNK...KNDBbBBK", "..........KnnDnnNK...KNDBBBnK", "...........KDDDDK....KBDnNNK", "...........KnDDK.....KBbbBDK",
  "............KKK......KBbbBDK", ".....................KnDBDnK", "......................KKKKK",
];
const ROBOT_TABLET = [
  "........KKKKKKKKKKKKKKKKKKKKKKK", "........KDnNnnnnnnnnnnnnnnnnNNnK", "......KKbDNnnnnnnnnnnnnnnnnnnNDBK", ".....KnbLDNnnnnnnnnnnnnnnnnnnNnbBK",
  ".....KbLLbNnnnnnnnnnnnnnnnnnnNnLbDK", "....KDbLbNNnnnnnnnnnnnnnnnnnnNNbbBNK", "....KBbbLWLNNnnnnnnnnnnnnnnNNNWLbbDK",
  "....KBbLLLLbNNnnnnnnnnnnnnnNbLLLLbBK", "....KBbbbLLbnKnnnnnnnnnnnnNNbLLbbBDK", "....KDBbbbBBnNnnnnnnnnnnnnNNBbbbBDDK",
  "....KnDBbbBDNNnnnnnnnnnnnnNNDBbbDDK", ".....KKDBDDnNnnnnnnnnnnnnnnNNDDBDK", ".......KNKKNnnnnnnnnnnnnnnnnNKKNK", ".......KDnNnNnnnnnnNNnnnNNNNNNNnK",
  ".......KnDNNNNNNNNNNNNNNNNNKNNNnK", "........KDnNKnnDnNKNNNKnnnnNKnDK", ".........KDNDLbbbbnnDNDbbbbbnnNK", ".........KKKbLLLbbDNKnBbbLbbBKK",
  "...........KbbbbbbDK.KBbbbbbBK", "...........KBbbbbbDK.KBbbbbBDK", "...........KBBbbbBnK.KDBBBBDnK", "...........KKDBBBDK...KDDDDDK",
  ".............KKKKK.....KKKKK",
];
const ROBOT_LAPTOP = [
  ".................................KKKKKKKKKKK", ".............................KKKKNNnnnnnnnnNK", "..........................KKKnnnnnnnnnnnnnnnK",
  "..........................KDnnnnnnnnnnnnnnnnK", "..........................KnnnnnnnnnnnnnnnnNK", ".........KKKKKKKKKKKKKKKKKDnnnnnnnnnnnnnnnnNK",
  ".........KDDnnNNNNNNNNNNNKnnnnnnnnDnnnnnnnnK", "........KDbbbDDBBBDDBBBBNnnnnnnnnWwnnnnnnnNK", ".......KnbbLLLnbbbbbbbbBKnnnnnnnnnWwnnnnnnKK",
  ".......KDbLLLLbnbbbbWLbbNnnnnnnnnnnWWnnnnnKK", ".......KDbLLLLLbNnDnnLbbNnnnnnnnnDWWnnnnnNK", ".......KDBbbbbLDLLLLbnbKnnnnnnnnDWWDnnnnnNK",
  ".......KnbBbbbbDLLLbbnnNnnnnnnnnDLnnnnnnnK", "........KDBBbbbbBBbDBnNNnnnnnnnnnnnnnnnnNK", "........KnnBBBBBnnnNNKKnnnnnnnnnnnnnnnnnKK",
  "........KbnNNnNNKKNNNNNnnnnnnnnnnnnnnnnNK", "........KbBDDNnnnnNKKKKNnnnnnnNNNNNnnnnNK", "........KDbbbNNNKKKLWLDKKNNNKKKNnnNKKKKK",
  ".........KbbbBDNNKLLLbbBKDDnNNDbbbBnK", ".........KNbBBNnBDLbbbbbNDnnDBbbbbBDK", ".........KNNBDNDBbLbbbbBNnNDBbbbbbBnK",
  "..........KKDDNDBbbbbbbDNnNBBbbbbbBK", "............KKKDDBbbbbBnKKKDBBbbbBnK", "...............KNDBBBBDK..KNDDDDDDK",
  "................KKDDDDKK...KKnDDDNK", ".................KKKKKK......KKKKK",
];
const ROBOT_SMALL = [
  "......KKKKK..........", ".....KWWLbbKKKK......", "....KWWLLbbKLbbK.....", "....KWLLbbbbLbbbK....", "..KKKLLbbbbbbbbbK....",
  ".KWWLLbbbbbbbbbbKKK..", "KWWLLbbbbbbbbbbbbLbK.", "KWLLbbbbbbbbbbbbbbbbK", "KLbbbKKKKKKKKKKKbbbbK", "KLbbKNNNNNNNNNNNKbbBK",
  "KbbbKNNNNNNNNNNNKbbBK", "KPbbKNNNNNNNNNNNKbBBK", ".KPbKNNNNNNNNNNNKbBK.", ".KPbKNNNNNNNNNNNKBBK.", ".KbbbKKKKKKKKKKKBBDK.",
  "..KPBbbbbbbbbBBBBDK..", "...KKKKKKKKKKKKKKK...", "...KKBKLLbbbbbBKBKK..", "..KLbDKLbbbbbbBKbbBK.", "..KbbKbbbbbbbbBDKbbK.",
  "..KbBKbbbbbbbBBDKBBK.", "..KBDKBBBBBBBBDDKBDK.", "...KK.KKKKKKKKKK.KK..",
];
const ROBOT_BOOT = ["KLbK", "KbbK", "KBBDK", "KKKKK"];

// Onde ficam a cabeça e o corpo em cada pose.
const ROBOT_BODIES = {
  stand: { rows: ROBOT_STAND, x: 6, y: 37, head: [4, 9] },
  jump: { rows: ROBOT_JUMP, x: 5, y: 31, head: [4, 5] },
  tablet: { rows: ROBOT_TABLET, x: 4, y: 36, head: [4, 8] },
  laptop: { rows: ROBOT_LAPTOP, x: 2, y: 34, head: [3, 11] },
};
const ROBOT = {
  idle: (f) => ({ face: "prompt", cursor: f % 14 < 8, by: beat(f, 14, 0, 1) }),
  listening: (f) => ({ face: "prompt", cursor: true, by: beat(f, 4, 0, 1), sparks: Math.floor(f / 4) % 3 }),
  thinking: (f) => ({ body: "tablet", face: "dots", count: 1 + Math.floor(f / 5) % 3, by: beat(f, 16, 0, 1, 1) }),
  talking: (f) => ({ face: "typing", count: beat(f, 2, 1, 3, 2, 4, 2, 5, 3), by: beat(f, 3, 0, 1) }),
  acting: (f) => ({ body: "laptop", face: "typing", count: Math.floor(f / 2) % 7, by: beat(f, 9, 0, 1), key: Math.floor(f / 2) % 3 }),
  waiting: (f) => ({ face: "ask", cursor: f % 12 < 9, by: beat(f, 8, 0, 1), arm: beat(f, 4, 0, 1) }),
  done: (f, age) => age < 36 ? { body: "jump", face: "happy", jump: [0, 3, 5, 6, 6, 5, 3, 0, 0][age % 9], arm: age % 9 > 1 && age % 9 < 6 ? 1 : 0 } : { ...ROBOT.idle(f), ...(age < 72 ? { face: "happy" } : {}) },
  trouble: (f) => ({ face: "hurt", by: 1, cursor: f % 20 < 14 }),
};

const ASK = [["xx", "..x", ".x", "", ".x"], [".xxx", "xx.xx", "...xx", "..xx", ".xx", "", ".xx", ".xx"]];
// O rosto é um terminal: o humor aparece no que está escrito nele. `u` é o tamanho do traço.
function terminal(c, x, y, look, big) {
  const on = (a, b, w = 1, h = 1) => fill(c, STEEL.G, x + a, y + b, w, h);
  const thick = big ? 2 : 1, tall = big ? 4 : 2, chevron = big ? 3 : 1, far = big ? 11 : 6, floor = big ? 7 : 4;
  const arc = (a) => { for (let i = 0; i < (big ? 3 : 2); i++) { on(a + i, floor - 1 - i, thick); on(a + (big ? 5 : 3) - i, floor - 1 - i, thick); } };
  const cross = (a) => { const n = big ? 5 : 3; for (let i = 0; i < n; i++) { on(a + i, i + 1, thick); on(a + n - 1 - i, i + 1, thick); } };
  if (look.face === "happy") { arc(big ? 1 : 0); return arc(big ? 11 : 6); }
  if (look.face === "hurt") { cross(big ? 1 : 0); return cross(big ? 11 : 6); }
  if (look.face === "dots") { for (let i = 0; i < 3; i++) if (i < look.count) on((big ? 3 : 1) + i * (big ? 5 : 3), big ? 4 : 2, thick, thick); return; }
  for (let i = 0; i <= tall * 2 - (big ? 1 : 0); i++) on(chevron + (i < tall ? i : tall * 2 - (big ? 1 : 0) - i), i, thick);
  if (look.face === "ask") {
    if (look.cursor) ASK[big ? 1 : 0].forEach((row, j) => [...row].forEach((k, i) => { if (k === "x") on(far + i, j); }));
    return;
  }
  if (look.face === "typing") return on(far - (big ? 2 : 1), floor, Math.min(look.count * (big ? 2 : 1) + 1, big ? 9 : 5), big ? 1 : 1);
  if (look.cursor) on(far, floor - (big ? 1 : 0), big ? 5 : 3, thick);
}
// As duas faíscas de quem está prestando atenção.
function sparks(c, x, y, stage) {
  if (stage === 2) return;
  const o = stage;
  for (const [a, b] of [[0, 4], [1, 3], [1, 2], [2, 1]]) fill(c, STEEL.b, x + a + o, y + b - o, 2);
  for (const [a, b] of [[2, 7], [3, 6], [5, 6]]) fill(c, STEEL.b, x + a + o, y + b, 2, 2);
}
function drawRobot(c, look) {
  const { by = 0, jump = 0, arm = 0 } = look, body = ROBOT_BODIES[look.body || "stand"];
  const top = body.y - jump, headX = body.head[0], headY = body.head[1] - jump + by;
  stamp(c, STEEL, ROBOT_HEAD, headX, headY);
  terminal(c, headX + 13, headY + 15, look, true);
  if (look.body === "jump" && arm) {
    // Braços para cima: o corpo sem eles, e eles três linhas acima.
    c.save(); c.beginPath(); c.rect(body.x + 9, top, 21, 40); c.clip(); stamp(c, STEEL, ROBOT_JUMP, body.x, top); c.restore();
    for (const x of [0, 30]) { c.save(); c.beginPath(); c.rect(body.x + x, 0, 9, top + 5); c.clip(); stamp(c, STEEL, ROBOT_JUMP, body.x, top - 3); c.restore(); }
    return;
  }
  stamp(c, STEEL, body.rows, body.x, top);
  if (!look.body) tie(c, body.x + 17, top + 2);
  if (look.body === "laptop") fill(c, STEEL.W, body.x + 16 + look.key * 2, top + 10 + (look.key % 2), 2);
}
function drawSmallRobot(c, look) {
  const { by = 0, jump = 0 } = look, y = 3 - Math.min(3, jump);
  for (const x of [6, 12]) stamp(c, STEEL, ROBOT_BOOT, 1 + x, y + 23);
  stamp(c, STEEL, ROBOT_SMALL, 1, y + by);
  terminal(c, 1 + 6, y + by + 9, look, false);
  for (const [a, b] of [[8, 18], [9, 19], [8, 20]]) fill(c, STEEL.w, 1 + a, y + by + b);
  fill(c, STEEL.w, 1 + 11, y + by + 20, 2);
  tie(c, 1 + 8, y + by + 17); speech(c, 25, 1, STEEL.D);
  if (mode === "code") { fill(c, STEEL.G, 1 + 3, y + by + 1, 14); fill(c, STEEL.K, 1 + 2, y + by, 16); }
  if (look.sparks !== undefined && mode !== "talk") sparks(c, 24, 4, look.sparks);
}
const robot = {
  w: 33, h: 30, look: (pose, f, age) => (ROBOT[pose] || ROBOT.idle)(f, age), draw: drawSmallRobot,
  big: { w: 52, h: 60, unit: 1, sinks: 5, lined: true, draw: drawRobot },
};

// O bloco do tema OpenCode: corpo claro, visor escuro e dois olhos que contam tudo.
const CHALK = { W: "#f6eee7", G: "#9a9998", K: "#060607", E: "#b4b3b1", F: "#f6eee7" };
const BLOCK = [
  "....WWWWWWWWWW....", "..WWWWWWWWWWWWWW..", ".WWWWWWWWWWWWWWWW.", "WWWWWWWWWWWWWWWWWW", "WWWWKKKKKKKKKKWWWW", "WWWKKKKKKKKKKKKWWW",
  "WWWKKKKKKKKKKKKWWW", "WWWKKKKKKKKKKKKWWW", "WWWKKKKKKKKKKKKWWW", "WWWKKKKKKKKKKKKWWG", "WWWKKKKKKKKKKKKWGG", "WWWWKKKKKKKKKKWGGG",
  "WWWWWWWWWWWWWWGGGG", "WWWWWWWWWWWWWGGGGG", ".WWWWWWWWWWWGGGGG.", "..WWWWWWWWWGGGGG..", "....WWWWWWGGGG....",
];
const CUBE = {
  idle: (f) => ({ shut: blink(f), ex: f % 120 > 96 ? 1 : f % 120 > 74 ? -1 : 0, by: beat(f, 14, 0, 1) }),
  listening: (f) => ({ wide: true, ey: -1, by: beat(f, 3, 0, 1), shut: blink(f) }),
  thinking: (f) => ({ ey: -1, ex: beat(f, 7, -1, 0, 1, 0), by: beat(f, 14, 0, 1) }),
  talking: (f) => ({ shut: blink(f), by: beat(f, 2, 0, 1), ey: beat(f, 4, 0, 1) }),
  acting: (f) => ({ walk: true, step: Math.floor(f / 2) % 4, ex: 1, by: beat(f, 2, 0, 1), shut: blink(f) }),
  waiting: (f) => ({ wide: true, shut: blink(f), ...(f % 28 < 6 ? { jump: [1, 3, 3, 2, 1, 0][f % 28] } : {}) }),
  done: (f, age) => age < 30 ? { happy: true, jump: [0, 2, 4, 4, 2, 0][age % 6] } : { ...CUBE.idle(f), happy: age < 60 },
  trouble: () => ({ shut: true, ey: 1, by: 1 }),
};
function drawBlock(c, look) {
  const { ex = 0, ey = 0, by = 0, jump = 0, step = 0 } = look, x = 1, y = 5 - jump, body = y + by;
  const lift = (k) => look.walk && step === k ? 1 : 0;
  fill(c, CHALK.F, x + 4 + lift(0), y + 18 - lift(0), 3, 2); fill(c, CHALK.F, x + 11 + lift(2), y + 18 - lift(2), 3, 2);
  stamp(c, CHALK, BLOCK, x, body);
  tie(c, x + 7, body + 12);
  for (const e of [x + 5 + ex, x + 11 + ex]) {
    const top = body + 7 + ey;
    if (mode === "code") for (const [a, b, w, h] of [[-1, -1, 4, 1], [-1, 2, 4, 1], [-1, 0, 1, 2], [2, 0, 1, 2]]) fill(c, "#7fc4e8", e + a, top + b, w, h);
    if (look.happy) { fill(c, CHALK.E, e - 1, top + 1); fill(c, CHALK.E, e, top, 2); fill(c, CHALK.E, e + 2, top + 1); }
    else if (look.shut) fill(c, CHALK.E, e, top + 1, 2);
    else fill(c, CHALK.E, e, top - (look.wide ? 1 : 0), 2, look.wide ? 3 : 2);
  }
}
const block = {
  w: 20, h: 25, look: (pose, f, age) => (CUBE[pose] || CUBE.idle)(f, age), draw: drawBlock,
  big: { w: 20, h: 25, unit: 2, sinks: 1, roams: true, draw: drawBlock },
};
