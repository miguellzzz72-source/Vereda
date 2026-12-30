// A setinha por cima da tela. Só desenha: quem age é o motor.
const ARROW = [
  "O............", "OO...........", "OBO..........", "OBBO.........", "OBBBO........", "OBBBBO.......", "OBBBBBO......", "OBBBBBBO.....", "OBBBBBBBO....",
  "OBBBBBBBBO...", "OBBBBBBBBBO..", "OBBBBBBOOOOO.", "OBBBOBBO.....", "OBBO.OBBO....", "OBO..OBBO....", "OO....OBBO...", ".......OO....",
];
// A seta tem a cor do tema.
function paintArrow() {
  const ink = $("arrow").getContext("2d"), body = getComputedStyle(document.documentElement).getPropertyValue("--arrow");
  ARROW.forEach((row, y) => [...row].forEach((k, x) => { if (k !== ".") { ink.fillStyle = k === "O" ? "#faf9f5" : body; ink.fillRect(x, y, 1, 1); } }));
}
addEventListener("dressed", paintArrow); addEventListener("load", paintArrow);

const cursor = $("cursor"), at = { x: 0, y: 60 };
let screen0 = null, turn = 0, hiding = 0;
const place = () => { cursor.style.transform = `translate(${at.x.toFixed(1)}px, ${at.y.toFixed(1)}px)`; };

// Migalhas de barro. A posição é calculada aqui porque a janela é recortada em volta.
const crumbs = new Set();
function crumb(dx, dy, life) {
  if (still) return;
  const el = document.createElement("i");
  el.className = "crumb"; document.body.append(el);
  crumbs.add({ el, x: at.x, y: at.y, dx, dy, life, born: performance.now() });
}
// Linhas da seta em pontos: o recorte segue o desenho pixel a pixel.
const ROWS = ARROW.map((row, y) => { const a = row.search(/[^.]/); return [a * 2, y * 2, (row.trimEnd().replace(/\.+$/, "").length - a) * 2, 2]; });
let drawing = false;
function draw() {
  if (drawing) return;
  drawing = true;
  const step = () => {
    const now = performance.now(), parts = [];
    if (cursor.classList.contains("on")) {
      const k = cursor.classList.contains("press") ? .8 : 1;
      for (const [x, y, w, h] of ROWS) parts.push([at.x + x * k, at.y + y * k, w * k, h * k, 0]);
      const tag = $("tag").getBoundingClientRect();
      if (tag.width) parts.push([tag.x - 1, tag.y - 1, tag.width + 2, tag.height + 2, tag.height / 2 + 1]);
    }
    for (const c of crumbs) {
      const t = (now - c.born) / c.life;
      if (t >= 1) { c.el.remove(); crumbs.delete(c); continue; }
      const e = 1 - (1 - t) ** 2, x = c.x + c.dx * e, y = c.y + c.dy * e;
      c.el.style.transform = `translate(${x}px, ${y}px)`; c.el.style.opacity = 1 - t;
      parts.push([x, y, 4, 4, 0]);
    }
    invoke("shape", { parts: parts.slice(0, 60) }).catch(fail);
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
  let last = 0;
  for (let k = 0; k < 1;) {
    if (time) await new Promise(requestAnimationFrame);
    if (me !== turn) return;
    k = time ? Math.min(1, (performance.now() - start) / time) : 1;
    const e = 1 - (1 - k) ** 3, u = 1 - e;
    at.x = u * u * from.x + 2 * u * e * bend.x + e * e * x; at.y = u * u * from.y + 2 * u * e * bend.y + e * e * y;
    if (e - last > .12 && e < .97) { last = e; crumb(0, 8, 480); }
    place();
  }
  moving = false; draw();
  if (/^(Clicando|Marcando|Escolhendo)/.test(label)) {
    cursor.classList.add("press"); setTimeout(() => { cursor.classList.remove("press"); draw(); }, 130);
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
