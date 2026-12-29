// Cursor, app de exemplo, demonstração e controles de revisão.
const ARROW = [
  "O............", "OO...........", "OBO..........", "OBBO.........", "OBBBO........", "OBBBBO.......", "OBBBBBO......", "OBBBBBBO.....", "OBBBBBBBO....",
  "OBBBBBBBBO...", "OBBBBBBBBBO..", "OBBBBBBOOOOO.", "OBBBOBBO.....", "OBBO.OBBO....", "OBO..OBBO....", "OO....OBBO...", ".......OO....",
];
const arrowInk = $("cursor-px").getContext("2d");
ARROW.forEach((row, y) => [...row].forEach((k, x) => {
  if (k !== ".") { arrowInk.fillStyle = k === "O" ? "#faf9f5" : "#d2683f"; arrowInk.fillRect(x, y, 1, 1); }
}));

const cursor = $("cursor"), at = { x: 0, y: 0 };
const place = () => { cursor.style.transform = `translate(${Math.round(at.x)}px, ${Math.round(at.y)}px)`; };
const local = (el) => {
  const r = el.getBoundingClientRect(), s = $("stage").getBoundingClientRect();
  return { x: r.left - s.left, y: r.top - s.top, w: r.width, h: r.height };
};
const spot = (el, fx = .5, fy = .6) => { const b = local(el); return { x: b.x + b.w * fx, y: b.y + b.h * fy }; };

let run = 0;
class Stopped extends Error {}
const wait = (ms, me) => new Promise((ok, no) => setTimeout(() => (me === run ? ok() : no(new Stopped())), ms));

// Migalhas de barro: ficam pelo caminho e saltam no clique.
function crumb(x, y, dx = 0, dy = 8, life = 520) {
  if (still) return;
  const c = document.createElement("i");
  c.className = "crumb"; c.style.left = `${x}px`; c.style.top = `${y}px`;
  $("stage").append(c);
  c.animate([{ opacity: .9, translate: "0 0" }, { opacity: 0, translate: `${dx}px ${dy}px` }], { duration: life, easing: "ease-out" }).onfinish = () => c.remove();
}

async function glide(target, tag, me) {
  const from = { ...at }, dx = target.x - from.x, dy = target.y - from.y, far = Math.hypot(dx, dy);
  const bend = { x: from.x + dx / 2 - dy * .16, y: from.y + dy / 2 + dx * .16 };
  $("cursor-tag").textContent = tag;
  cursor.classList.add("on");
  const time = still ? 0 : Math.min(640, 280 + far * .5), start = performance.now();
  let last = 0;
  for (let k = 0; k < 1;) {
    await new Promise(requestAnimationFrame);
    if (me !== run) throw new Stopped();
    k = time ? Math.min(1, (performance.now() - start) / time) : 1;
    const e = 1 - (1 - k) ** 3, u = 1 - e;
    at.x = u * u * from.x + 2 * u * e * bend.x + e * e * target.x;
    at.y = u * u * from.y + 2 * u * e * bend.y + e * e * target.y;
    if (e - last > .07 && e < .97) { last = e; crumb(at.x, at.y); }
    place();
  }
}
async function press(me) {
  cursor.classList.add("press");
  for (const [x, y] of [[-18, -10], [-12, 14], [14, -16], [20, 8], [2, -22]]) crumb(at.x, at.y, x, y, 380);
  await wait(130, me); cursor.classList.remove("press"); await wait(110, me);
}
async function type(el, text, me, speed = 15) {
  for (let i = 1; i <= text.length; i++) { el.textContent = text.slice(0, i); await wait(still ? 0 : speed, me); }
}
function aim(el) {
  const b = local(el), a = $("aim");
  Object.assign(a.style, { left: `${b.x - 10}px`, top: `${b.y - 10}px`, width: `${b.w + 20}px`, height: `${b.h + 20}px` });
  a.classList.add("on");
}

function resetMail() {
  for (const id of ["m-to", "m-sub", "m-text"]) $(id).textContent = "";
  $("m-edit").classList.remove("open"); $("m-sent").classList.remove("on");
  $("aim").classList.remove("on"); cursor.classList.remove("on", "press");
}
function fillMail(day) {
  $("m-edit").classList.add("open");
  $("m-to").textContent = "Ana Ribeiro"; $("m-sub").textContent = "Reunião mudou de dia"; $("m-text").textContent = BODY(day);
}

// Só as últimas palavras cabem na ilha.
async function hear(text, me) {
  setState("listening"); await wait(650, me);
  const words = text.split(" "), el = faces.querySelector(".face:last-child .heard");
  for (let i = 1; i <= words.length; i++) {
    let tail = words.slice(0, i);
    while (tail.join(" ").length > 25) tail = tail.slice(1);
    el.textContent = (tail.length < i ? "… " : "") + tail.join(" ");
    await wait(125, me);
  }
  await wait(320, me);
}
const work = (text, step, pose = "acting") => setState(pose, pill(text, blocks(step) + stopKey));

async function demo() {
  const me = ++run;
  show(""); resetMail(); $("mail").classList.add("low");
  Object.assign(at, spot(island, .5, 1)); place();
  try {
    setState("idle"); await wait(1100, me);
    await hear(ASK, me);
    setState("thinking"); await wait(1100, me);
    setState("answering");
    const say = $("say"), line = say.textContent; say.textContent = "";
    await type(say, line, me, 24); await wait(700, me);
    work("Abrindo uma nova mensagem", 0);
    await glide(spot($("m-new")), "Nova mensagem", me); await press(me); $("m-edit").classList.add("open");
    work("Escrevendo para a Ana", 1);
    await glide(spot($("m-to").parentElement, .3), "Escrevendo", me); await press(me);
    await type($("m-to"), "Ana Ribeiro", me, 26);
    await type($("m-sub"), "Reunião mudou de dia", me, 20);
    await type($("m-text"), BODY("quinta"), me);
    await hear("Na verdade, sexta", me);
    work("Trocando quinta por sexta", 1);
    $("m-text").innerHTML = BODY("<mark>quinta</mark>"); await wait(520, me);
    $("m-text").innerHTML = BODY("<mark>sexta</mark>"); await wait(620, me);
    setState("verifying"); await wait(1200, me); $("m-text").textContent = BODY("sexta");
    setState("waiting"); cursor.classList.remove("on"); await wait(320, me); aim($("m-send"));
  } catch (error) { if (!(error instanceof Stopped)) throw error; }
}

async function send() {
  const me = ++run;
  try {
    fillMail("sexta"); $("aim").classList.remove("on");
    work("Enviando", 3);
    Object.assign(at, spot(island, .4, 1)); place();
    await glide(spot($("m-send")), "Enviar", me); await press(me);
    $("m-sent").classList.add("on"); cursor.classList.remove("on");
    work("Vendo se a mensagem saiu", 3, "verifying"); await wait(900, me);
    setState("done"); await wait(3400, me); setState("idle");
  } catch (error) { if (!(error instanceof Stopped)) throw error; }
}
function stop() { run++; resetMail(); setState("idle"); }

function show(view) {
  const c = $("companion");
  c.hidden = !view; $("mail").hidden = !!view; $("r-view").value = view;
  if (view) { resetMail(); c.classList.toggle("solo", view === "welcome"); c.innerHTML = VIEWS[view](); }
}
// Escolher um estado mostra a cena parada correspondente.
function freeze(id) {
  run++; show(""); resetMail();
  if (["acting", "waiting", "verifying", "done"].includes(id)) fillMail(id === "acting" ? "quinta" : "sexta");
  setState(id);
  if (id === "acting") { Object.assign(at, spot($("m-text"), .55, .35)); place(); $("cursor-tag").textContent = "Escrevendo"; cursor.classList.add("on"); }
  if (id === "waiting") aim($("m-send"));
  if (id === "done") $("m-sent").classList.add("on");
}
function theme(name) {
  document.documentElement.dataset.theme = name;
  $("r-theme").textContent = name === "dark" ? "Tema claro" : "Tema escuro";
  drawPaper();
}

$("r-state").innerHTML = Object.entries(STATES).filter(([, s]) => !s.hidden).map(([id, s]) => `<option value="${id}">${s.name}</option>`).join("");
$("r-state").onchange = (e) => freeze(e.target.value);
$("r-view").onchange = (e) => { run++; setState("idle"); show(e.target.value); };
$("r-screen").onchange = (e) => { $("stage").dataset.screen = e.target.value; };
$("r-play").onclick = demo;
const wear = (who) => { chosen = who; localStorage.setItem("mascote", who); $("r-mascot").value = who; };
$("r-mascot").onchange = (e) => {
  if (e.target.value !== "minha") return wear(e.target.value);
  $("r-mascot").value = chosen; $("r-file").value = ""; $("r-file").click();
};
$("r-file").onchange = (e) => {
  const file = e.target.files[0]; if (!file) return;
  const reader = new FileReader();
  reader.onload = async () => {
    try {
      await loadOwn(reader.result); wear("minha");
      localStorage.setItem("mascote-imagem", reader.result);
    } catch { alert("Não consegui guardar essa imagem. Tente uma menor, em PNG."); }
  };
  reader.readAsDataURL(file);
};
$("r-mascot").value = chosen;
$("r-theme").onclick = () => theme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
island.onpointerenter = () => island.dataset.state === "idle" && setState("hint");
island.onpointerleave = () => island.dataset.state === "hint" && setState("idle");
island.onclick = (e) => {
  const what = e.target.closest("[data-do]")?.dataset.do;
  if (what === "send") send(); else if (what) stop(); else if (["idle", "hint"].includes(island.dataset.state)) demo();
};
addEventListener("keydown", (e) => { if (e.key === "Escape") stop(); });
$("companion").addEventListener("submit", (e) => e.preventDefault());
$("companion").addEventListener("click", (e) => {
  const b = e.target.closest("button"); if (!b) return;
  if (b.dataset.view) show(b.dataset.view);
  else if (b.role === "switch") b.setAttribute("aria-checked", b.getAttribute("aria-checked") !== "true");
  else if (b.parentElement.classList.contains("seg")) for (const o of b.parentElement.children) o.setAttribute("aria-pressed", o === b);
});

const wanted = new URLSearchParams(location.search);
theme(wanted.get("tema") === "escuro" ? "dark" : "light");
setState("idle");
if (wanted.get("janela")) show(wanted.get("janela"));
else if (wanted.get("estado")) freeze(wanted.get("estado"));
else demo();
