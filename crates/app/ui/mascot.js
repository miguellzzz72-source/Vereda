// O elenco: quem mora na ilha em cada tema, os mascotes à parte e o relógio que anima todos.
const POT = [
  "..BBBBBBBB..", ".BBBBBBBBBB.", "BBBBBBBBBBBB", "BBBBBBBBBBBB", "BBBBBBBBBBBB",
  "BBBBBBBBBBBB", "BBBBBBBBBBBB", "DBBBBBBBBBBD", ".DDDDDDDDDD.",
];
const LEAF = "#9aa564", LEAF_DARK = "#7b8548";
const own = { image: null };

function drawPixel(c, pose, f, age) {
  const { by = 0, jump = 0, wing, shut, step = 0, hx = 0, hy = 0 } = poseOf(pose, f, age);
  const x = 5, y = 4 + by - jump;
  const arm = y + (wing || pose === "listening" ? 2 : 3);
  dot(c, "B", x, y, 12, 8);
  dot(c, "B", x - 3, arm, 3, 3);
  dot(c, "B", x + 12, arm, 3, 3);
  for (let i = 0; i < 4; i++) {
    const lifted = step && i % 2 === step - 1;
    dot(c, "B", x + [0, 3, 7, 10][i], y + 8, 2, lifted ? 2 : 3);
  }
  const eyes = y + 2 + Math.max(0, hy);
  for (const offset of [2, 9]) dot(c, "K", x + offset + hx, eyes, 1, shut ? 1 : 2);
}

function drawPot(c, pose, f, age) {
  const { hx = 0, hy = 0, by = 0, shut, wing, jump = 0, step = 0, clay, dots = 0, open } = poseOf(pose, f, age);
  const x = 5, y = 7 - jump + (pose === "trouble" ? 1 : by), floor = 16 - jump;
  // Pés: alternam ao andar.
  dot(c, "D", x + 2, floor, 3, step === 1 ? 1 : 2); dot(c, "D", x + 7, floor, 3, step === 2 ? 1 : 2);
  // Broto: balança, sobe ao ouvir e murcha quando há problema.
  const sway = pose === "trouble" ? 1 : beat(f, 5, 0, 0, 1, 0, 0, -1), up = pose === "listening" || wing ? 1 : 0;
  fill(c, LEAF_DARK, x + 6, y - 2, 1, 2);
  if (pose === "trouble") { fill(c, LEAF, x + 7, y - 2, 3, 1); fill(c, LEAF_DARK, x + 9, y - 1); }
  else { fill(c, LEAF, x + 7 + sway, y - 3 - up, 3, 2); fill(c, LEAF_DARK, x + 7, y - 2 - up, 1, 1 + up); fill(c, LEAF, x + 3 + sway, y - 4 - up, 3, 2); fill(c, LEAF_DARK, x + 5, y - 2 - up, 1, 1 + up); }
  blit(c, POT, x, y);
  // Bracinhos.
  const arm = wing ? 0 : clay ? 4 : 5;
  dot(c, "D", x - 1, y + arm, 1, 3); dot(c, "D", x + 12, y + arm, 1, 3);
  // Rosto: os olhos acompanham o que ele faz.
  const ex = x + 3 + (pose === "acting" ? 1 : hx), ey = y + 3 + Math.max(-1, hy);
  for (const e of [ex, ex + 5]) shut ? dot(c, "K", e, ey + 1, 2, 1) : dot(c, "K", e, ey, 1, 2);
  dot(c, "P", x + 1, y + 5); dot(c, "P", x + 10, y + 5);
  if (open || pose === "done") dot(c, "K", x + 5, y + 5, 2, 1);
  if (clay) { dot(c, "M", x + 3, y + 6, 6, 3); dot(c, "L", x + 3, y + 6, 6, 1); }
  for (let i = 0; i < dots; i++) dot(c, "W", 16 + i * 2, 2);
}

// Imagem do usuário: mantém a proporção e ganha o balanço da pose.
const FINE = 12; // Ela pede uma tela mais fina que a dos pixels.
function drawOwn(c, pose, f, age) {
  const { hy = 0, by = 0, jump = 0 } = poseOf(pose, f, age), w = BIRD_W * FINE, h = BIRD_H * FINE;
  const fitTo = Math.min((w * .82) / own.image.width, (h * .8) / own.image.height);
  const iw = own.image.width * fitTo, ih = own.image.height * fitTo;
  c.imageSmoothingEnabled = own.image.width > 96;
  c.drawImage(own.image, (w - iw) / 2, h - ih - (jump + Math.max(0, -hy) - by * .5) * FINE - FINE * .5, iw, ih);
}

// `w` e `h` são a tela em pixels. Na ilha, `size` é o tamanho em pontos (sem ele, um ponto por
// pixel), `at` o lugar dentro da cápsula e do cartão, e `room` o espaço que o texto deixa.
const classic = (paint, more) => ({ w: BIRD_W, h: BIRD_H, paint, size: [28, 23], at: { pill: [11, 5], typing: [11, 7], card: [16, 9] }, room: { pill: 44, card: 31 }, ...more });
const CAST = {
  vereda: { ...anteater, at: { pill: [10, 2], typing: [10, 4], card: [16, 8] }, room: { pill: 50, listening: 55, typing: 55, card: 38 } },
  claude: classic(drawPixel),
  codex: { ...robot, at: { pill: [12, 2], typing: [12, 4], card: [18, 7] }, room: { pill: 45, listening: 58, typing: 60, card: 32 } },
  open_code: { ...block, at: { pill: [13, 3], typing: [13, 5], card: [17, 9] }, room: { pill: 43, card: 29 } },
  passaro: classic(drawBird), broto: classic(drawPot),
  minha: classic(drawOwn, { w: BIRD_W * FINE, h: BIRD_H * FINE }),
};
// Sem outra escolha, o mascote é o do tema.
let chosen = localStorage.getItem("mascote") || "tema";
const living = () => (chosen === "minha" && !own.image) || !CAST[chosen] ? face : chosen;

const loadOwn = (data) => new Promise((ok, no) => {
  const image = new Image();
  image.onload = () => { own.image = image; ok(); };
  image.onerror = () => no(new Error("imagem inválida"));
  image.src = data;
});
const recall = () => { const image = localStorage.getItem("mascote-imagem"); if (chosen === "minha" && image) loadOwn(image).then(() => dispatchEvent(new Event("dressed"))).catch(() => { chosen = "tema"; }); };
recall();
// A escolha feita nos ajustes vale na ilha na mesma hora.
addEventListener("storage", (e) => {
  if (e.key === "mascote") chosen = e.newValue || "tema";
  recall(); dispatchEvent(new Event("dressed"));
});

// Um relógio só para todos os desenhos em pixel, a 12 quadros por segundo.
let frame = 0;
const onFrame = [];
// Quanto cada pixel do desenho mede, sem cair no meio de um pixel da tela.
const crisp = (unit) => Math.max(1, Math.round(unit * devicePixelRatio)) / devicePixelRatio;
function paint() {
  if (document.hidden) return;
  for (const el of document.querySelectorAll("canvas[data-pose]")) {
    if (el.key !== el.dataset.pose) { el.key = el.dataset.pose; el.since = frame; }
    const base = CAST[el.dataset.who || living()], actor = el.dataset.big ? { ...base, ...base.big } : base;
    const age = still ? 999 : frame - el.since, f = still ? 5 : frame;
    const look = actor.look?.(el.dataset.pose, f, age), drawn = look && `${mode} ${el.dataset.who || living()} ${JSON.stringify(look)}`;
    // Parado entre um gesto e outro, não há o que redesenhar.
    if (drawn && drawn === el.drawn) continue;
    el.drawn = drawn;
    if (el.width !== actor.w || el.height !== actor.h) { el.width = actor.w; el.height = actor.h; }
    const c = el.getContext("2d");
    c.clearRect(0, 0, el.width, el.height);
    look ? actor.draw(c, look) : actor.paint(c, el.dataset.pose, f, age);
  }
}
function tick() { frame++; paint(); for (const run of onFrame) run(still ? 5 : frame); }
// Um mascote com mais ou menos `tall` pontos de altura, no tamanho inteiro mais próximo.
function mascotTag(pose, tall, who) {
  const actor = CAST[who || living()], versions = actor.size ? [] : [[actor, ""], ...(actor.big?.lined ? [[actor.big, "1"]] : [])];
  let best = { w: actor.w / actor.h * tall, h: tall, big: "", off: Infinity };
  for (const [version, big] of versions) for (let unit = 1; unit <= 8; unit++) {
    const h = version.h * unit, off = Math.abs(Math.log(h / tall));
    if (off < best.off) best = { w: version.w * unit, h, big, off };
  }
  return `<canvas class="px" data-pose="${pose}" ${who ? `data-who="${who}"` : ""} ${best.big ? 'data-big="1"' : ""} style="width:${best.w}px;height:${best.h}px" aria-hidden="true"></canvas>`;
}
addEventListener("DOMContentLoaded", () => { tick(); setInterval(tick, 1000 / 12); });
