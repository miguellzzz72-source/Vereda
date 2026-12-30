// Os mascotes compartilham as poses e a grade de 22 × 18 pixels.
const POT = [
  "..BBBBBBBB..", ".BBBBBBBBBB.", "BBBBBBBBBBBB", "BBBBBBBBBBBB", "BBBBBBBBBBBB",
  "BBBBBBBBBBBB", "BBBBBBBBBBBB", "DBBBBBBBBBBD", ".DDDDDDDDDD.",
];
const LEAF = "#9aa564", LEAF_DARK = "#7b8548";
const own = { image: null };
const DEFAULT_MASCOT = "pixel";
let chosen = localStorage.getItem("mascote") || DEFAULT_MASCOT;

function drawPixel(c, pose, f, age, ox = 0, oy = 0) {
  const { by = 0, jump = 0, wing, shut, step = 0, hx = 0, hy = 0 } = (POSES[pose] || POSES.idle)(f, age);
  const x = ox + 5, y = oy + 4 + by - jump;
  const arm = y + (wing || pose === "listening" ? 2 : 3);
  dot(c, "B", x, y, 12, 8);
  dot(c, "B", x - 3, arm, 3, 3);
  dot(c, "B", x + 12, arm, 3, 3);
  for (let i = 0; i < 4; i++) {
    const lifted = step && i % 2 === step - 1;
    dot(c, "B", x + [0, 3, 7, 10][i], y + 8, 2, lifted ? 2 : 3);
  }
  const eye = y + 2 + Math.max(0, hy);
  for (const offset of [2, 9]) dot(c, "K", x + offset + hx, eye, 1, shut ? 1 : 2);
}

function drawPot(c, pose, f, age, ox = 0, oy = 0) {
  const { hx = 0, hy = 0, by = 0, shut, wing, jump = 0, step = 0, clay, dots = 0, open } = (POSES[pose] || POSES.idle)(f, age);
  const x = ox + 5, y = oy + 7 - jump + (pose === "trouble" ? 1 : by), floor = oy + 16 - jump;
  // Pés: alternam ao andar.
  dot(c, "D", x + 2, floor, 3, step === 1 ? 1 : 2); dot(c, "D", x + 7, floor, 3, step === 2 ? 1 : 2);
  // Broto: balança, sobe ao ouvir e murcha quando há problema.
  const sway = pose === "trouble" ? 1 : [0, 0, 1, 0, 0, -1][Math.floor(f / 5) % 6], up = pose === "listening" || wing ? 1 : 0;
  const leaf = (k, a, b, w = 1, h = 1) => { c.fillStyle = k; c.fillRect(a, b, w, h); };
  leaf(LEAF_DARK, x + 6, y - 2, 1, 2);
  if (pose === "trouble") { leaf(LEAF, x + 7, y - 2, 3, 1); leaf(LEAF_DARK, x + 9, y - 1); }
  else { leaf(LEAF, x + 7 + sway, y - 3 - up, 3, 2); leaf(LEAF_DARK, x + 7, y - 2 - up, 1, 1 + up); leaf(LEAF, x + 3 + sway, y - 4 - up, 3, 2); leaf(LEAF_DARK, x + 5, y - 2 - up, 1, 1 + up); }
  blit(c, POT, x, y);
  // Bracinhos.
  const arm = wing ? 0 : clay ? 4 : 5;
  dot(c, "D", x - 1, y + arm, 1, 3); dot(c, "D", x + 12, y + arm, 1, 3);
  // Rosto: os olhos acompanham o que ele faz.
  const ex = x + 3 + (pose === "acting" ? 1 : hx), ey = y + 3 + Math.max(-1, hy);
  for (const e of [ex, ex + 5]) shut ? dot(c, "K", e - 0, ey + 1, 2, 1) : dot(c, "K", e, ey, 1, 2);
  dot(c, "P", x + 1, y + 5); dot(c, "P", x + 10, y + 5);
  if (open) dot(c, "K", x + 5, y + 5, 2, 1);
  else if (pose === "done") dot(c, "K", x + 5, y + 5, 2, 1);
  if (clay) { dot(c, "M", x + 3, y + 6, 6, 3); dot(c, "L", x + 3, y + 6, 6, 1); }
  for (let i = 0; i < dots; i++) dot(c, "W", ox + 16 + i * 2, oy + 2);
}

// Imagem do usuário: mantém a proporção e ganha o balanço da pose.
function drawOwn(c, pose, f, age, x, y, w, h) {
  const { hy = 0, by = 0, jump = 0 } = (POSES[pose] || POSES.idle)(f, age), unit = h / 18;
  const fitTo = Math.min((w * .82) / own.image.width, (h * .8) / own.image.height);
  const iw = own.image.width * fitTo, ih = own.image.height * fitTo;
  c.imageSmoothingEnabled = own.image.width > 96;
  c.drawImage(own.image, x + (w - iw) / 2, y + h - ih - (jump + Math.max(0, -hy) - by * .5) * unit - unit * .5, iw, ih);
}
const drawMascot = (c, pose, f, age, ox = 0, oy = 0) => (chosen === "minha" && own.image
  ? drawOwn(c, pose, f, age, ox, oy, BIRD_W, BIRD_H)
  : ({ passaro: drawBird, broto: drawPot }[chosen] || drawPixel)(c, pose, f, age, ox, oy));

const loadOwn = (data) => new Promise((ok, no) => {
  const image = new Image();
  image.onload = () => { own.image = image; ok(); };
  image.onerror = () => no(new Error("imagem inválida"));
  image.src = data;
});
if (localStorage.getItem("mascote-imagem")) loadOwn(localStorage.getItem("mascote-imagem")).catch(() => { if (chosen === "minha") chosen = DEFAULT_MASCOT; });

// A escolha feita nos ajustes vale na ilha na mesma hora.
addEventListener("storage", (e) => {
  if (e.key === "mascote") chosen = e.newValue || DEFAULT_MASCOT;
  const image = localStorage.getItem("mascote-imagem");
  if (chosen === "minha" && image) loadOwn(image).catch(() => { chosen = DEFAULT_MASCOT; });
});

paint();
setInterval(paint, 1000 / 12);
