// Papel de parede: papel com fibra e camadas de terra, como uma gravura.
function drawPaper() {
  const canvas = document.getElementById("paper"), box = canvas.getBoundingClientRect();
  const scale = Math.min(devicePixelRatio || 1, 2), w = box.width, h = box.height;
  canvas.width = w * scale; canvas.height = h * scale;
  const c = canvas.getContext("2d"), css = getComputedStyle(document.documentElement);
  const paper = css.getPropertyValue("--paper").trim(), line = css.getPropertyValue("--engrave").trim(), fibre = css.getPropertyValue("--fibre").trim();
  c.scale(scale, scale);
  c.fillStyle = paper; c.fillRect(0, 0, w, h);

  let seed = 7;
  const rnd = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;
  c.strokeStyle = fibre; c.lineWidth = .7;
  for (let i = 0; i < (w * h) / 210; i++) {
    const x = rnd() * w, y = rnd() * h, l = 3 + rnd() * 9;
    c.globalAlpha = .1 + rnd() * .28;
    c.beginPath(); c.moveTo(x, y); c.lineTo(x + l, y + (rnd() - .5) * 1.600); c.stroke();
  }

  // O morro sobe para a direita; cada camada repete a de cima, um pouco mais mansa.
  const bump = (x, at, wide, tall) => tall * Math.exp(-(((x - at) / wide) ** 2));
  const ridge = (x, d) => {
    const u = x / w, soft = 1 - d * .55;
    return h * (1.030 - .5 * soft * (1 / (1 + Math.exp(-(u - .72 - d * .1) * 9))) - bump(u, .56 + d * .05, .1, .1 * soft) - bump(u, .9, .08, .05 * soft) + d * .56 - .012 * Math.sin(u * 13 + d * 7) * soft);
  };
  const from = w * .3, layers = Math.round(h / 7.500);
  c.lineCap = "round";
  for (let i = 0; i < layers; i++) {
    const d = i / layers, band = Math.sin(d * 23) + Math.sin(d * 9 + 1) * .7;
    c.beginPath(); c.moveTo(from, h);
    for (let x = from; x <= w + 12; x += 12) c.lineTo(x, ridge(x, d));
    c.lineTo(w + 12, h); c.closePath(); c.globalAlpha = 1; c.fillStyle = paper; c.fill();
    c.strokeStyle = line;
    const strokes = band > .35 ? 4 : 1;
    for (let k = 0; k < strokes; k++) {
      for (let x = from; x < w;) {
        const l = 5 + rnd() * (strokes > 1 ? 13 : 44), y0 = ridge(x, d) + k * 1.700, y1 = ridge(x + l, d) + k * 1.700;
        if (y0 < h + 4) {
          c.globalAlpha = .45 + rnd() * .5; c.lineWidth = .7 + rnd() * (strokes > 1 ? 1.500 : .7);
          c.beginPath(); c.moveTo(x, y0 + (rnd() - .5)); c.lineTo(x + l, y1 + (rnd() - .5)); c.stroke();
        }
        x += l + rnd() * (strokes > 1 ? 4 : 7);
      }
    }
  }
  c.globalAlpha = 1;
}
addEventListener("resize", () => { clearTimeout(drawPaper.later); drawPaper.later = setTimeout(drawPaper, 120); });
