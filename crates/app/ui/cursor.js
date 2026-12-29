// A setinha por cima da tela. Só desenha: quem age é o motor.
const ARROW = [
  "O............", "OO...........", "OBO..........", "OBBO.........", "OBBBO........", "OBBBBO.......", "OBBBBBO......", "OBBBBBBO.....", "OBBBBBBBO....",
  "OBBBBBBBBO...", "OBBBBBBBBBO..", "OBBBBBBOOOOO.", "OBBBOBBO.....", "OBBO.OBBO....", "OBO..OBBO....", "OO....OBBO...", ".......OO....",
];
const ink = $("arrow").getContext("2d");
ARROW.forEach((row, y) => [...row].forEach((k, x) => { if (k !== ".") { ink.fillStyle = k === "O" ? "#faf9f5" : "#d2683f"; ink.fillRect(x, y, 1, 1); } }));

const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
const cursor = $("cursor"), at = { x: innerWidth / 2, y: 60 };
let screen0 = [0, 0, 1], turn = 0, hiding = 0;
const place = () => { cursor.style.transform = `translate(${at.x.toFixed(1)}px, ${at.y.toFixed(1)}px)`; };

function crumb(dx, dy, life) {
  if (calm) return;
  const c = document.createElement("i");
  c.className = "crumb"; c.style.left = `${at.x}px`; c.style.top = `${at.y}px`;
  document.body.append(c);
  c.animate([{ opacity: .9, translate: "0 0" }, { opacity: 0, translate: `${dx}px ${dy}px` }], { duration: life, easing: "ease-out" }).onfinish = () => c.remove();
}
async function glide(x, y, label) {
  const me = ++turn, from = { ...at }, dx = x - from.x, dy = y - from.y, far = Math.hypot(dx, dy);
  const bend = { x: from.x + dx / 2 - dy * .12, y: from.y + dy / 2 + dx * .12 };
  $("tag").textContent = label;
  cursor.classList.toggle("left", x > innerWidth - 240); cursor.classList.toggle("up", y > innerHeight - 90);
  cursor.classList.add("on");
  const time = calm || label === "Desenhando" ? 0 : Math.min(230, 90 + far * .3), start = performance.now();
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
  if (/^(Clicando|Marcando|Escolhendo)/.test(label)) {
    cursor.classList.add("press"); setTimeout(() => cursor.classList.remove("press"), 130);
    for (const [cx, cy] of [[-18, -10], [-12, 14], [14, -16], [20, 8], [2, -22]]) crumb(cx, cy, 380);
  }
}
place();
on("screen", (origin) => { screen0 = origin; });
on("gesture", (g) => {
  clearTimeout(hiding);
  if (g.at) glide((g.at[0] - screen0[0]) / screen0[2], (g.at[1] - screen0[1]) / screen0[2], g.label);
  else $("tag").textContent = g.label;
});
on("ended", () => { hiding = setTimeout(() => { cursor.classList.remove("on"); hiding = setTimeout(() => invoke("hide_cursor").catch(fail), 220); }, 700); });
