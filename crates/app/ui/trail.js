// A paisagem do Vereda: morros em curvas de nível, buritis e a trilha. Cada gesto feito leva o
// mascote um pouco adiante, e a tarefa acaba quando ele chega aos buritis.
const curve = (w, base, bumps, squash = 1) => {
  const points = [];
  for (let x = 0; x <= w; x += w / 40) {
    const y = bumps.reduce((sum, [at, wide, high]) => sum - high * squash * Math.exp(-(((x / w - at) / wide) ** 2)), base);
    points.push(`${x.toFixed(1)} ${y.toFixed(1)}`);
  }
  return `M${points.join("L")}`;
};
// Um morro: a crista e, abaixo dela, as curvas que se afastam nos altos e se juntam nos vales.
function hill(w, h, base, bumps, lines) {
  let out = `<path class="ground" d="${curve(w, base, bumps)}L${w} ${h}L0 ${h}Z"/><path class="crest" d="${curve(w, base, bumps)}"/>`;
  for (let i = 1; i <= lines; i++) out += `<path d="${curve(w, base + i * i * .35 + i * 2.4, bumps, 1 - i / (lines + 3))}"/>`;
  return out;
}
const hills = (w, h, lines = [13, 11, 7]) => `<svg class="hills" viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMaxYMax slice" aria-hidden="true">
  ${hill(w, h, h * .82, [[1.02, .2, h * .62], [.72, .13, h * .3]], lines[0])}${hill(w, h, h * .9, [[.63, .17, h * .32], [1, .12, h * .2]], lines[1])}${hill(w, h, h * .99, [[.34, .16, h * .16], [.86, .14, h * .22]], lines[2])}</svg>`;

const PALM = [
  "...LL...LL...", ".LLLLL.LLLLL.", "LLDDLLLLLDDLL", "LD.LLDLDLL.DL", "L..LD.T.DL..L", "..LL..T..LL..", "..L...T...L..", "......T......", "......T......", "......TS.....", "......TS.....", "......TS.....", "......TS.....", "......TS.....",
];
const palm = (x, y, size) => `<g class="palm" transform="translate(${x} ${y}) scale(${size})">${PALM.flatMap((row, j) => [...row].map((k, i) => k === "." ? "" : `<path class="${{ L: "leaf", D: "leaf under", T: "trunk", S: "trunk under" }[k]}" d="M${i} ${j}h1v1h-1z"/>`)).join("")}</g>`;

const TRAIL = { w: 240, h: 300, path: "M26 280C96 292 196 270 190 232S42 214 46 172S178 152 180 114S146 84 88 82" };
// Ninguém sabe quantos gestos faltam: cada um avança menos que o anterior, e só o fim chega lá.
const progress = (count, finished) => finished ? 100 : 100 - 100 / (1 + count * .2);
const reached = new Map();
function trail(id, count, finished, pose, to = progress(count, finished)) {
  const { w, h, path } = TRAIL, from = reached.get(id) ?? to;
  return `<div class="trail" data-trail="${id}" data-to="${to}" data-count="${count}" style="--at:${from}" role="img" aria-label="${finished ? "Trilha completa" : "Trilha em andamento"}">
    <svg viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">${hill(w, h, 118, [[.52, .3, 46], [1, .16, 22]], 9)}${palm(134, 38, 2)}${palm(166, 58, 1.600)}${hill(w, h, 196, [[.12, .26, 42], [.86, .22, 50]], 8)}${hill(w, h, 262, [[.7, .3, 34], [0, .2, 16]], 7)}
    <path class="way" d="${path}"/><path class="walked" pathLength="100" d="${path}"/><g class="stops"></g></svg>
    <div class="walker">${mascotTag(pose, 46)}</div></div>`;
}
// Depois de desenhada: marca as paradas e anda até onde a tarefa chegou.
function walkTrail() {
  for (const el of document.querySelectorAll("[data-trail]")) {
    const { trail: id, to, count } = el.dataset, way = el.querySelector(".way"), long = way.getTotalLength();
    el.querySelector(".stops").innerHTML = Array.from({ length: Math.min(+count, 24) }, (_, i) => {
      // Num trabalho as etapas são conhecidas, e as paradas ficam a distâncias iguais.
      const spot = id.startsWith("job") ? ((i + 1) / +count) * 92 : progress(i + 1, false);
      const { x, y } = way.getPointAtLength((long * spot) / 100);
      return `<rect x="${Math.round(x) - 2}" y="${Math.round(y) - 2}" width="4" height="4"/>`;
    }).join("");
    // Quem anda de lado vira para onde a trilha vai; no fim, olha para os buritis.
    const at = (long * to) / 100, back = +to < 100 && way.getPointAtLength(at + 1).x < way.getPointAtLength(at).x;
    el.querySelector(".walker").classList.toggle("back", back && !!CAST[living()].big?.roams);
    if (reached.get(id) !== undefined && reached.get(id) !== +to) requestAnimationFrame(() => requestAnimationFrame(() => el.style.setProperty("--at", to)));
    reached.set(id, +to);
  }
}
