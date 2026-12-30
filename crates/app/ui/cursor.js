// A setinha por cima da tela. Só desenha: quem age é o motor.
// O desenho cabe numa caixa de `SIZE` pontos, e a ponta fica em `TIP`: é ela que clica.
const SIZE = 34, TIP = 5, SHAPE = [[0, 0], [16.5, 6.5], [9, 9.5], [6, 17]];
// Pinta a seta em pixels inteiros da tela e devolve as linhas pintadas, em pontos:
// o recorte da janela segue exatamente o desenho.
function paintArrow(k) {
  const el = $("arrow"), dpr = devicePixelRatio || 1, side = Math.ceil(SIZE * dpr), tip = Math.round(TIP * dpr);
  el.width = el.height = side; el.style.width = el.style.height = `${side / dpr}px`; el.style.left = el.style.top = `${-tip / dpr}px`;
  const ink = el.getContext("2d", { willReadFrequently: true });
  ink.setTransform(dpr * k, 0, 0, dpr * k, tip, tip);
  ink.beginPath(); SHAPE.forEach(([x, y]) => ink.lineTo(x, y)); ink.closePath();
  ink.lineJoin = "round";
  for (const [color, width] of [["#fff", 7.6], ["#0b0b0c", 3.4]]) { ink.strokeStyle = ink.fillStyle = color; ink.lineWidth = width; ink.stroke(); ink.fill(); }
  const { data } = ink.getImageData(0, 0, side, side), rows = [];
  for (let y = 0; y < side; y++) {
    let first = -1, last = -1;
    for (let x = 0; x < side; x++) if (data[(y * side + x) * 4 + 3] > 110) { if (first < 0) first = x; last = x; }
    if (first < 0) continue;
    const before = rows.at(-1);
    if (before?.[0] === first && before[2] === last + 1 - first && before[1] + before[3] === y) before[3]++; else rows.push([first, y, last + 1 - first, 1]);
  }
  return rows.map((row) => row.map((v, i) => (i < 2 ? v - tip : v) / dpr));
}
let rows = paintArrow(1);

const cursor = $("cursor"), at = { x: 0, y: 60 };
let screen0 = null, turn = 0, hiding = 0;
// Sempre num pixel inteiro: entre dois, a borda ficaria borrada e fora do recorte.
const whole = (v) => Math.round(v * devicePixelRatio) / devicePixelRatio;
const place = () => { cursor.style.transform = `translate(${whole(at.x)}px, ${whole(at.y)}px)`; };

// Migalhas do clique. A posição é calculada aqui porque a janela é recortada em volta.
const crumbs = new Set();
function crumb(dx, dy, life) {
  if (still) return;
  const el = document.createElement("i");
  el.className = "crumb"; document.body.append(el);
  crumbs.add({ el, x: at.x, y: at.y, dx, dy, life, born: performance.now() });
}
let drawing = false;
function draw() {
  if (drawing) return;
  drawing = true;
  const step = () => {
    const now = performance.now(), parts = [];
    if (cursor.classList.contains("on")) {
      for (const [x, y, w, h] of rows) parts.push([whole(at.x) + x, whole(at.y) + y, w, h, 0]);
      const tag = $("tag").getBoundingClientRect();
      // Para dentro: o que sobrasse do recorte apareceria como uma borda clara.
      const [x, y] = [whole(tag.x + .49), whole(tag.y + .49)];
      if (tag.width) parts.push([x, y, whole(tag.right - .49) - x, whole(tag.bottom - .49) - y, tag.height / 2]);
    }
    for (const c of crumbs) {
      const t = (now - c.born) / c.life;
      if (t >= 1) { c.el.remove(); crumbs.delete(c); continue; }
      const e = 1 - (1 - t) ** 2, x = whole(c.x + c.dx * e), y = whole(c.y + c.dy * e);
      c.el.style.transform = `translate(${x}px, ${y}px)`; c.el.style.opacity = 1 - t;
      parts.push([x, y, 4, 4, 0]);
    }
    invoke("shape", { parts: parts.slice(0, 200) }).catch(fail);
    if (moving || crumbs.size || cursor.classList.contains("press")) requestAnimationFrame(step); else drawing = false;
  };
  step();
}
let moving = false;

async function glide(x, y, label) {
  const me = ++turn, from = { ...at }, dx = x - from.x, dy = y - from.y, far = Math.hypot(dx, dy);
  const bend = { x: from.x + dx / 2 - dy * .12, y: from.y + dy / 2 + dx * .12 };
  $("tag").textContent = label;
  cursor.classList.toggle("left", x > screen0[3] / screen0[2] - 240); cursor.classList.toggle("up", y > screen0[4] / screen0[2] - 90);
  cursor.classList.add("on"); moving = true; draw();
  const time = still || label === "Desenhando" ? 0 : Math.min(230, 90 + far * .3), start = performance.now();
  for (let k = 0; k < 1;) {
    if (time) await new Promise(requestAnimationFrame);
    if (me !== turn) return;
    k = time ? Math.min(1, (performance.now() - start) / time) : 1;
    const e = 1 - (1 - k) ** 3, u = 1 - e;
    at.x = u * u * from.x + 2 * u * e * bend.x + e * e * x; at.y = u * u * from.y + 2 * u * e * bend.y + e * e * y;
    place();
  }
  moving = false; draw();
  if (/^(Clicando|Marcando|Escolhendo)/.test(label)) {
    cursor.classList.add("press"); rows = paintArrow(.84); draw();
    setTimeout(() => { cursor.classList.remove("press"); rows = paintArrow(1); draw(); }, 130);
    for (const [cx, cy] of [[-18, -10], [-12, 14], [14, -16], [20, 8], [2, -22]]) crumb(cx, cy, 380);
  }
}
place();
on("screen", (origin) => { if (!screen0) at.x = origin[3] / origin[2] / 2; screen0 = origin; });
on("gesture", (g) => {
  clearTimeout(hiding);
  if (g.at) glide((g.at[0] - screen0[0]) / screen0[2], (g.at[1] - screen0[1]) / screen0[2], g.label);
  else { $("tag").textContent = g.label; draw(); }
});
on("ended", () => { hiding = setTimeout(() => { cursor.classList.remove("on"); draw(); invoke("hide_cursor").catch(fail); }, 700); });
