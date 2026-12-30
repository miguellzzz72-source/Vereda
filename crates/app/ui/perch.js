// O mascote que sobe na ilha para trabalhar: aparece por trás dela, anda ou senta em cima e
// desce quando é hora de conversar. A janela é recortada no contorno dele, pixel a pixel.
const island = $("island"), perch = $("perch"), raft = $("raft");
const sketch = document.createElement("canvas"), shade = document.createElement("canvas"), next = document.createElement("canvas");
// Estas telas são lidas a cada quadro; na memória comum isso custa bem menos que na placa de vídeo.
for (const el of [sketch, shade, next, perch]) el.getContext("2d", { willReadFrequently: true });
// Quanto do corpo ainda está escondido atrás da ilha em cada quadro da subida. Os primeiros
// quadros esperam a ilha acabar de descer.
const CLIMB = [1, 1, 1, 1, .7, .38, .12, 0];
// A tela dele tem largura fixa, para um quadro encaixar no outro mesmo se a ilha crescer.
const SPAN = 380;
let climbed = 0, walked = 0, facing = 1, perchPose = "idle", perchSince = 0, perchKey = "", islandWidth = 100;
const canClimb = () => !!CAST[living()].big;

function outline(c, actor, x, y) {
  if (actor.lined) return;
  // Uma borda da cor da ilha: ele aparece bem até sobre uma janela branca.
  shade.width = sketch.width; shade.height = sketch.height;
  const s = shade.getContext("2d");
  s.drawImage(sketch, 0, 0); s.globalCompositeOperation = "source-in";
  s.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--island"); s.fillRect(0, 0, shade.width, shade.height);
  for (const [a, b] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) c.drawImage(shade, x + a, y + b);
}
// Vai e volta pela ilha enquanto age, a partir do meio; pensando, fica onde parou. As pontas
// da ilha são redondas, e ele não pisa nelas.
const EDGE = 5;
function stroll(actor, across) {
  const wide = actor.body || actor.w, middle = -Math.round(wide / 2);
  const right = Math.floor(across / 2) - EDGE - actor.w - middle, left = EDGE - Math.floor(across / 2) - middle;
  if (!actor.roams || right - left < 4) { facing = 1; return middle; }
  if (perchPose === "acting" && !still) walked += facing * 2;
  if (walked >= right) { walked = right; facing = -1; }
  if (walked <= left) { walked = left; facing = 1; }
  return middle + walked;
}

// Onde há desenho, e só isso, em retângulos; linhas iguais viram um só.
let shown = { w: 0, h: 0, solid: new Uint8Array(0) }, runs = [];
function solidOf(c, w, h) {
  const data = c.getImageData(0, 0, w, h).data, solid = new Uint8Array(w * h);
  for (let i = 0; i < solid.length; i++) solid[i] = data[i * 4 + 3] ? 1 : 0;
  return { w, h, solid };
}
function trace({ w, h, solid }) {
  const found = [];
  let before = new Map();
  for (let y = 0; y < h; y++) {
    const now = new Map();
    for (let x = 0; x < w; x++) {
      if (!solid[y * w + x]) continue;
      const from = x;
      while (x < w && solid[y * w + x]) x++;
      const key = `${from} ${x}`, run = before.get(key) || [from, y, x - from, 0];
      if (!run[3]) found.push(run);
      run[3]++; now.set(key, run);
    }
    before = now;
  }
  return found;
}
const onScreen = () => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)));

// O que o recorte mostra sem estar pintado aparece como uma mancha. Por isso ele encolhe antes
// de o desenho mudar, para o que os dois quadros têm em comum, e só cresce depois.
let presenting = false;
async function present(unit, sinks) {
  presenting = true;
  try {
    const fresh = solidOf(next.getContext("2d"), next.width, next.height), same = shown.w === fresh.w && shown.h === fresh.h;
    runs = same ? trace({ ...fresh, solid: fresh.solid.map((on, i) => on & shown.solid[i]) }) : [];
    await cutOut();
    if (perch.width !== next.width || perch.height !== next.height) { perch.width = next.width; perch.height = next.height; }
    Object.assign(perch.style, { width: `${next.width * unit}px`, height: `${next.height * unit}px`, bottom: `calc(100% - ${sinks * unit}px)` });
    const c = perch.getContext("2d");
    c.clearRect(0, 0, perch.width, perch.height); c.drawImage(next, 0, 0); perch.hidden = false;
    await onScreen();
    shown = fresh; runs = trace(fresh);
    await cutOut();
  } finally { presenting = false; }
}
function paintPerch(f) {
  const actor = CAST[living()].big, wanted = raft.classList.contains("up") && !!actor, top = CLIMB.length - 1;
  // Seis passos por segundo bastam, e pesam metade.
  if (presenting || (!still && f % 2 && climbed === top && wanted)) return;
  climbed = still ? (wanted ? top : 0) : Math.max(0, Math.min(top, climbed + (wanted ? 1 : climbed > 4 ? -1 : -4)));
  // O de dentro da ilha só volta quando o de cima acabou de descer.
  raft.classList.toggle("away", wanted || climbed > 0);
  if (!actor || !climbed) {
    if (!perch.hidden) { perch.hidden = true; shown = { w: 0, h: 0, solid: new Uint8Array(0) }; runs = []; perchKey = ""; walked = 0; facing = 1; cutOut(); }
    return;
  }
  const unit = crisp(actor.unit), span = Math.ceil(SPAN / unit / 2) * 2;
  const x = stroll(actor, Math.floor(islandWidth / unit)), look = CAST[living()].look(perchPose, f, still ? 999 : f - perchSince);
  const key = JSON.stringify([look, x, facing, climbed, unit, face, mode]);
  if (key === perchKey) return;
  perchKey = key;
  sketch.width = actor.w; sketch.height = actor.h;
  const s = sketch.getContext("2d");
  if (facing < 0) { s.translate(actor.w, 0); s.scale(-1, 1); }
  actor.draw(s, look);
  // Uma linha a mais em cima e embaixo, para a borda não ser cortada.
  next.width = span; next.height = actor.h + 2;
  const c = next.getContext("2d"), hiddenRows = Math.round(CLIMB[climbed] * (actor.h + 1));
  // Enquanto sobe, nada aparece na frente da ilha.
  if (hiddenRows) { c.beginPath(); c.rect(0, 0, span, next.height - actor.sinks - 1); c.clip(); }
  outline(c, actor, span / 2 + x, 1 + hiddenRows);
  c.drawImage(sketch, span / 2 + x, 1 + hiddenRows);
  present(unit, actor.sinks + 1).catch(fail);
}
function posePerch(pose) {
  if (pose !== perchPose) { perchPose = pose; perchSince = frame; }
}
onFrame.push(paintPerch);

// O recorte da janela: a ilha, no que ela era e continua sendo, e o contorno do mascote.
let lastCut = "", lastBox = null;
function cutOut() {
  const r = island.getBoundingClientRect(), was = lastBox || r;
  lastBox = r;
  let x = Math.max(r.left, was.left), y = Math.max(r.top, was.top), w = Math.min(r.right, was.right) - x, h = Math.min(r.bottom, was.bottom) - y;
  // Num computador ocupado ela pula longe entre dois quadros; sumir seria pior que uma mancha.
  if (h < r.height / 2) ({ x, y, width: w, height: h } = r);
  const parts = [[x, y, w, h, Math.min(parseFloat(getComputedStyle(island).borderTopLeftRadius), h / 2)]];
  if (runs.length) {
    const p = perch.getBoundingClientRect(), unit = p.width / perch.width;
    for (const [a, b, c, d] of runs) parts.push([p.x + a * unit, p.y + b * unit, c * unit, d * unit, 0]);
  }
  const asked = JSON.stringify(parts);
  if (asked === lastCut) return;
  lastCut = asked;
  return invoke("shape", { parts }).catch(fail);
}
