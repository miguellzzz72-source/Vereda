// A ilha: uma peça só, que muda de forma conforme o motor conta o que faz.
const island = $("island"), faces = $("faces"), mascot = $("mascot");
const stopKey = '<button class="stop" type="button" data-do="stop" aria-label="Parar"><i></i></button>';
const goKey = '<button class="go" type="submit" aria-label="Pedir"><canvas data-icon="go" width="9" height="9"></canvas></button>';
const pill = (html, pose) => ({ kind: "pill", pose, html });
const card = (html, pose) => ({ kind: "card", pose, html: `<header><b>${NAME}</b><button type="button" class="close" data-do="close" aria-label="Fechar"></button></header>${html}` });
const text = (value, cls = "") => `<p class="serif line ${cls}">${esc(value)}</p>`;
const say = (value, caret) => `<p class="say ${value.length > 130 ? "long scroll" : ""}"><span data-say>${esc(value)}</span>${caret ? '<i class="caret"></i>' : ""}</p>`;

let running = false, done = 0, last = "", label = "", saidUntil = 0, later = 0, asking = false, version = 0, draft = "";

function setState(id, face, width) {
  const old = [...faces.children];
  version++;
  clearTimeout(later);
  island.dataset.state = id; island.dataset.kind = face.kind; mascot.dataset.pose = face.pose;
  const el = document.createElement("div");
  el.className = `face ${face.kind}`; el.innerHTML = face.html;
  if (width) el.style.width = `${width}px`;
  faces.append(el); el.querySelectorAll("[data-icon]").forEach(icon); fit(el);
  el.animate([{ opacity: 0, translate: "0 6px" }, { opacity: 1, translate: "0 0" }], { duration: still ? 0 : 240, delay: still ? 0 : 70, fill: "backwards", easing: "ease-out" });
  for (const gone of old) {
    gone.inert = true;
    gone.animate([{ opacity: 1 }, { opacity: 0 }], { duration: still ? 0 : 100, fill: "forwards" }).onfinish = () => gone.remove();
  }
  return el;
}
function fit(face = faces.lastElementChild) {
  if (!face) return;
  const w = Math.ceil(face.offsetWidth), h = face.offsetHeight;
  island.style.width = `${w}px`; island.style.height = `${h}px`;
  island.style.borderRadius = `${face.classList.contains("card") ? 19 : h / 2}px`;
  follow();
}
// Enquanto a ilha muda de forma, o recorte da janela acompanha quadro a quadro.
const SHADE = 8;
let following = 0;
function follow() {
  const until = performance.now() + (still ? 0 : 520), me = ++following;
  const anchor = $("anchor").getBoundingClientRect();
  const step = () => {
    if (me !== following) return;
    const r = island.getBoundingClientRect();
    const round = Math.min(parseFloat(getComputedStyle(island).borderTopLeftRadius), r.height / 2);
    invoke("shape", { parts: [
      [anchor.x, -10, anchor.width, anchor.bottom + 10, 10],
      [r.x - SHADE, r.y - 2, r.width + SHADE * 2, r.height + 2 + SHADE, round + SHADE],
    ] }).catch(fail);
    if (performance.now() < until) requestAnimationFrame(step);
  };
  step();
}
const ICONS = {
  go: ["....X....", "...XXX...", "..XXXXX..", ".XX.X.XX.", "....X....", "....X....", "....X....", "....X....", "........."],
  book: ["XXXX.XXXX", "X..XXX..X", "X...X...X", "X...X...X", "X...X...X", "X...X...X", "XXX.X.XXX", "..XXXXX..", "........."],
};
function icon(el) {
  el.style.width = el.style.height = "9px";
  const c = el.getContext("2d"); c.fillStyle = el.dataset.icon === "go" ? "#1f120c" : "#c4bdb0";
  ICONS[el.dataset.icon].forEach((row, y) => [...row].forEach((k, x) => k === "X" && c.fillRect(x, y, 1, 1)));
}

const idle = () => setState("idle", pill(`<button class="wake" type="button" aria-label="Escrever um pedido para ${NAME}">${NAME}</button>`, "idle"));
// Volta ao repouso sozinha, a menos que a pessoa esteja lendo com o mouse em cima.
const rest = (ms) => { const v = version; later = setTimeout(() => v === version && (island.matches(":hover") ? rest(1200) : idle()), ms); };
const blocks = () => `<span class="blocks">${"<i></i>".repeat(Math.min(done, 6))}<i class="now"></i></span>`;

// Escrever: um pedido novo, ou uma mudança no que está em andamento.
function write() {
  const hint = running ? "Mudou de ideia? Escreva aqui" : "O que você quer que eu faça?";
  const el = setState("typing", pill(`<form data-form><input maxlength="8000" autocomplete="off" spellcheck="false" aria-label="${hint}" placeholder="${hint}"><button class="book" type="button" data-do="book" aria-label="Abrir o caderno"><canvas data-icon="book" width="9" height="9"></canvas></button>${goKey}</form>`, "listening"), 430);
  const field = el.querySelector("input");
  field.value = draft; field.oninput = () => { draft = field.value; };
  field.focus();
}
const drafting = () => island.dataset.state === "typing" && !!draft.trim();
// O atalho abre o campo; de novo, com ele vazio, fecha.
function call() {
  if (asking) return faces.lastElementChild.querySelector("[data-do=deny]")?.focus();
  if (island.dataset.state !== "typing") return write();
  draft ? faces.lastElementChild.querySelector("input").focus() : leave();
}
const wave = '<span class="wave" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i></span>';
const thinking = () => setState("thinking", pill(text("Pensando…") + wave + stopKey, "thinking"));
function acting() { setState("acting", pill(text(label) + blocks() + stopKey, "acting")); }
const busyElsewhere = () => island.dataset.state === "typing" || asking;

// O que o modelo diz fica na tela tempo de ler, mesmo que ele já esteja agindo.
function calmly(show) {
  if (busyElsewhere()) return;
  const wait = saidUntil - Date.now();
  if (wait <= 0) return show();
  clearTimeout(later);
  const v = version; later = setTimeout(() => v === version && !busyElsewhere() && show(), wait);
}
function speak(value) {
  if (busyElsewhere()) return;
  const el = setState("saying", card(say(value, true), "talking")), span = el.querySelector("[data-say]"), v = version;
  saidUntil = Date.now() + Math.min(5000, 900 + value.length * 32);
  if (still) return;
  el.style.minHeight = `${el.offsetHeight}px`;
  span.textContent = "";
  let i = 0;
  const tick = setInterval(() => {
    if (v !== version || i >= value.length) return clearInterval(tick);
    i += 2; span.textContent = value.slice(0, i);
  }, 22);
}

on("call", call);
on("began", (request) => { running = true; done = 0; last = request; saidUntil = 0; thinking(); });
on("gesture", (g) => { label = g.label; calmly(acting); });
on("trace", ({ event: e }) => {
  if (e.type === "said") speak(e.text);
  else if (e.type === "phase_changed" && e.phase === "planning") calmly(thinking);
  else if (e.type === "action_finished" && e.delivery === "delivered") done++;
  else if (e.type === "model_slow" && !busyElsewhere()) setState("slow", card(`${say("O modelo está demorando.")}<p class="note">Já são ${Math.round(e.waited_ms / 1000)} segundos. Pode esperar ou parar.</p><div class="acts"><button class="no" type="button" data-do="stop">Parar</button></div>`, "thinking"));
});
on("question", (q) => {
  asking = true;
  const where = [q.window, q.app].filter(Boolean).map(esc).join(", em ");
  setState("waiting", card(`${say(`Posso ${q.action}?`)}<div class="paper scroll">${where ? `Em ${where}` : "No seu computador"}<small>${esc(q.details)}</small></div>${q.reasons.length ? `<p class="note">${esc(q.reasons.map((r) => r[0].toUpperCase() + r.slice(1)).join(". "))}.</p>` : ""}<div class="acts"><button class="yes" type="button" data-do="allow">Pode fazer</button><button class="no" type="button" data-do="deny">Não faça</button></div>`, "waiting"));
});
on("question_closed", () => { if (!asking) return; asking = false; if (running) thinking(); });
on("ended", (end) => {
  running = false; asking = false; saidUntil = 0;
  // Quem está escrevendo não é interrompido; o resultado fica no caderno.
  if (drafting()) return;
  if (end.kind === "completed") { setState("done", end.text ? card(say(end.text), "done") : pill(text("Pronto."), "done")); return rest(Math.min(14000, 4000 + end.text.length * 45)); }
  if (end.kind === "question") {
    setState("asked", card(`${say(end.text)}<form data-form><input maxlength="8000" autocomplete="off" aria-label="Sua resposta" placeholder="Sua resposta">${goKey}</form>`, "waiting"));
    return;
  }
  if (end.kind === "cancelled") { setState("cancelled", pill(text("Parei."), "idle")); return rest(1600); }
  const again = '<button class="yes" type="button" data-do="again">Tentar de novo</button>', choose = '<button class="no" type="button" data-do="settings">Abrir os ajustes</button>';
  const note = { auth: "Entre de novo na conta do provedor e tente outra vez.", quota: "Espere ela voltar ou escolha outro provedor.", stalled: "Tente explicar de outro jeito." }[end.kind] || end.text;
  setState("trouble", card(`${say(ENDINGS[end.kind] || ENDINGS.failed)}<p class="note">${esc(note)}</p><div class="acts">${again}${choose}</div>`, "trouble"));
});

faces.addEventListener("submit", (e) => {
  e.preventDefault();
  const request = e.target.querySelector("input").value.trim();
  if (!request) return;
  draft = ""; thinking();
  invoke("ask", { text: request }).catch((error) => setState("trouble", card(`${say("Não consegui começar.")}<p class="note">${esc(error)}</p>`, "trouble")));
});
island.addEventListener("click", (e) => {
  const what = e.target.closest("[data-do]")?.dataset.do;
  if (what === "stop") invoke("stop").catch(fail);
  else if (what === "allow" || what === "deny") { asking = false; invoke("answer", { yes: what === "allow" }).catch(fail); if (running) thinking(); }
  else if (what === "close") { if (asking) invoke("answer", { yes: false }).catch(fail); asking = false; leave(); }
  else if (what === "again") invoke("ask", { text: last }).catch(fail);
  else if (what === "settings") { invoke("open_companion", { view: "settings" }).catch(fail); idle(); }
  else if (what === "book") { invoke("open_companion", { view: "diary" }).catch(fail); running ? thinking() : idle(); }
  else if (!e.target.closest("form") && island.dataset.kind === "pill" && island.dataset.state !== "typing" && !asking) write();
});
// Sair do campo devolve o teclado ao programa em que a pessoa estava.
function leave() { running ? thinking() : idle(); invoke("give_back").catch(fail); }
addEventListener("keydown", (e) => { if (e.key === "Escape") { if (island.dataset.state === "typing") { draft = ""; leave(); } else if (running) invoke("stop").catch(fail); else idle(); } });
addEventListener("blur", () => {
  const field = faces.lastElementChild?.querySelector("input");
  if (island.dataset.state === "typing" && !field?.value) running ? thinking() : idle();
});
addEventListener("contextmenu", (e) => { e.preventDefault(); invoke("open_companion", { view: "diary" }).catch(fail); });

idle();
document.fonts.ready.then(() => fit());
