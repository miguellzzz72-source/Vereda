// A ilha: uma peça só, que muda de forma conforme o motor conta o que faz.
const faces = $("faces"), mascot = $("mascot");
const stopKey = '<button class="stop" type="button" data-do="stop" aria-label="Parar"><i></i></button>';
const goKey = '<button class="go" type="submit" aria-label="Pedir"><span aria-hidden="true"></span></button>';
const pill = (html, pose) => ({ kind: "pill", pose, html });
const card = (html, pose) => ({ kind: "card", pose, html: `<header><b>${NAME}</b><button type="button" class="close" data-do="close" aria-label="Fechar"></button></header>${html}` });
const text = (value, cls = "") => `<p class="serif line ${cls}">${esc(value)}</p>`;
const say = (value, caret) => `<p class="say ${value.length > 130 ? "long scroll" : ""}"><span data-say>${esc(value)}</span>${caret ? '<i class="caret"></i>' : ""}</p>`;

let running = false, done = 0, last = "", label = "", saidUntil = 0, later = 0, asking = false, version = 0, draft = "", missed = null, offer = null, proposal = "", lastSaid = "", visitor = null;

const ABOVE = new Set(["thinking", "acting", "done"]);
function setState(id, view, width) {
  const old = [...faces.children].filter((el) => !el.inert);
  version++;
  clearTimeout(later);
  island.dataset.state = id; island.dataset.kind = view.kind; mascot.dataset.pose = view.pose;
  // Pensando, agindo ou comemorando, ele sobe na ilha. A balsa fica embaixo até o repouso.
  const climbs = canClimb() && ABOVE.has(id);
  raft.classList.toggle("up", climbs); raft.classList.toggle("low", climbs || (canClimb() && running));
  if (climbs) posePerch(view.pose);
  const el = document.createElement("div");
  el.className = `face ${view.kind} ${climbs ? "bare" : ""}`; el.innerHTML = view.html;
  seat(id, view.kind);
  if (width) el.style.width = `${width}px`;
  faces.append(el);
  fit(el);
  el.animate([{ opacity: 0, translate: "0 3px" }, { opacity: 1, translate: "0 0" }], { duration: still ? 0 : 160, delay: still ? 0 : 30, fill: "backwards", easing: "ease-out" });
  for (const gone of old) {
    gone.inert = true;
    gone.animate([{ opacity: getComputedStyle(gone).opacity }, { opacity: 0 }], { duration: still ? 0 : 100, fill: "forwards" }).onfinish = () => gone.remove();
  }
  return el;
}
function fit(face = faces.lastElementChild) {
  if (!face) return;
  const w = Math.ceil(face.getBoundingClientRect().width / 2) * 2, h = face.offsetHeight;
  raft.style.width = `${w}px`; raft.style.height = `${h}px`; islandWidth = w;
  island.style.borderRadius = `${face.classList.contains("card") ? 15 : h / 2}px`;
  follow();
}
// Dentro da ilha, cada mascote tem o seu lugar e o seu tamanho.
function seat(id, kind) {
  const { w, h, size, at, room } = CAST[living()], [x, y] = kind === "card" ? at.card : at[id === "typing" ? "typing" : "pill"];
  const [wide, tall] = size || [w * crisp(1), h * crisp(1)];
  mascot.style.width = `${wide}px`; mascot.style.height = `${tall}px`; mascot.style.translate = `${x}px ${y}px`;
  island.style.setProperty("--room", `${(kind === "pill" && room[id]) || room[kind]}px`);
}
// Enquanto a ilha muda de forma, o recorte da janela acompanha quadro a quadro.
let following = 0;
function follow() {
  const until = performance.now() + (still ? 60 : 800), me = ++following;
  const step = () => {
    if (me !== following) return;
    cutOut();
    if (performance.now() < until) requestAnimationFrame(step);
  };
  step();
}
function idle() {
  setState("idle", pill(`<button class="wake" type="button" aria-label="Escrever um pedido para ${NAME}">${NAME}</button>`, "idle"));
  // Uma versão nova espera a ilha ficar à toa, e é oferecida uma vez só.
  if (offer) { const v = version; later = setTimeout(() => v === version && suggest(), 3000); }
}
function suggest() {
  if (!offer || localStorage.getItem("versao-oferecida") === offer) return;
  localStorage.setItem("versao-oferecida", offer);
  setState("update", card(`${say(`A versão ${offer} está pronta.`)}<p class="note">Leva alguns segundos: eu fecho, atualizo e volto.</p><div class="acts"><button class="yes" type="button" data-do="update">Atualizar agora</button><button class="no" type="button" data-do="close">Depois</button></div>`, "done"));
}
// Volta ao repouso sozinha, a menos que a pessoa esteja lendo com o mouse em cima.
const rest = (ms) => { const v = version; later = setTimeout(() => v === version && (island.matches(":hover") ? rest(1200) : idle()), ms); };
const blocks = () => `<span class="blocks">${"<i></i>".repeat(Math.min(done, 6))}<i class="now"></i></span>`;

// O modo fica à vista ao lado do campo. Tab, com o campo vazio, passa para o próximo.
const modeChip = () => `<button class="chip" type="button" data-do="mode" title="Trocar de modo (Tab)" aria-label="Modo ${MODES[mode].name}. Trocar">${MODES[mode].name}</button>`;
const modeWidth = () => 34 + MODES[mode].name.length * 7;
function nextMode() { const all = Object.keys(MODES), next = all[(all.indexOf(mode) + 1) % all.length]; draft = faces.lastElementChild.querySelector("input")?.value || ""; changeMode(next); write(); invoke("set_mode", { mode: next }).catch(fail); }
// Escrever: um pedido novo, ou uma mudança no que está em andamento.
function write() {
  if (hearing()) invoke("stop_listening").catch(fail);
  const hint = running ? "Mudou de ideia? Escreva aqui" : MODES[mode].ask;
  const el = setState("typing", pill(`<form data-form>${running ? "" : modeChip()}<input maxlength="8000" autocomplete="off" spellcheck="false" aria-label="${hint}" placeholder="${hint}"><button class="book" type="button" data-do="book" aria-label="Abrir o caderno" title="Abrir o caderno"><span aria-hidden="true"></span></button>${goKey}</form>`, "listening"), 366 + (running ? 0 : modeWidth()));
  const field = el.querySelector("input");
  field.value = draft; field.oninput = () => { draft = field.value; };
  field.focus();
}
const drafting = () => island.dataset.state === "typing" && !!draft.trim();
// O atalho abre o microfone, ou o campo sem a voz ligada; de novo, fecha.
function call(voice) {
  if (asking) return faces.lastElementChild.querySelector("[data-do=deny]")?.focus();
  if (hearing()) return hush();
  if (island.dataset.state !== "typing") return voice ? hear() : write();
  draft ? faces.lastElementChild.querySelector("input").focus() : leave();
}
const wave = '<span class="wave" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i></span>';

// Ouvir: as barras seguem a voz, e o texto aparece conforme é entendido.
const hearing = () => island.dataset.state === "listening";
const tail = (value) => value.length > 46 ? `…${value.slice(-45).trimStart()}` : value;
function hear() {
  missed = null;
  setState("listening", pill(text("Ouvindo…") + wave.replace("wave", "wave live"), "listening"));
  invoke("listen").catch(fail);
}
function hush() { invoke("stop_listening").catch(fail); unheard(""); }
// Depois da escuta, volta ao que estava acontecendo.
function unheard(value) {
  island.dataset.state = "heard";
  invoke("give_back").catch(fail);
  if (missed) return ended(missed);
  if (running) return thinking();
  if (!value) return idle();
  setState("heard", pill(text(value), "idle")); rest(1500);
}
function heard(v) {
  const face = faces.lastElementChild;
  if (v.kind === "trouble") {
    missed = null;
    return setState("trouble", card(`${say("Não consegui ouvir.")}<p class="note">${esc(v.text)}</p><div class="acts"><button class="yes" type="button" data-do="type">Escrever</button><button class="no" type="button" data-do="settings">Abrir os ajustes</button></div>`, "trouble"));
  }
  if (!hearing()) return;
  if (v.kind === "level") face.style.setProperty("--level", v.value.toFixed(2));
  else if (v.kind === "partial") { face.querySelector(".line").textContent = tail(v.text); fit(face); }
  else if (v.kind === "understanding") {
    face.querySelector(".wave").classList.remove("live");
    const line = face.querySelector(".line");
    if (line.textContent === "Ouvindo…") { line.textContent = "Entendendo…"; fit(face); }
  }
  else if (v.kind === "said") {
    // O que ele entendeu fica à vista antes de a tarefa andar.
    setState("understood", pill(text(tail(v.text)), "listening"));
    saidUntil = Date.now() + 1200; if (running) calmly(thinking);
  }
  else unheard(v.kind === "did" ? v.text : "Não ouvi nada.");
}
const thinking = () => setState("thinking", pill(text(visitor ? `${visitor} no comando` : "Pensando…") + wave + stopKey, "thinking"));
function acting() { setState("acting", pill(text(label) + blocks() + stopKey, "acting")); }
const busyElsewhere = () => island.dataset.state === "typing" || hearing() || asking;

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
on("voice", heard);
on("began", ({ request, guest }) => {
  running = true; done = 0; visitor = guest; if (!guest) last = request;
  if (hearing()) invoke("stop_listening").catch(fail);
  if (island.dataset.state === "understood") return calmly(thinking);
  saidUntil = 0; thinking();
});
on("gesture", (g) => { label = g.label; calmly(acting); });
on("trace", ({ event: e }) => {
  if (e.type === "said") { lastSaid = e.text; speak(e.text); }
  else if (e.type === "phase_changed" && e.phase === "planning") calmly(thinking);
  else if (e.type === "action_finished" && e.delivery === "delivered") done++;
  else if (e.type === "model_slow" && !busyElsewhere()) setState("slow", card(`${say("O modelo está demorando.")}<p class="note">Já são ${Math.round(e.waited_ms / 1000)} segundos. Pode esperar ou parar.</p><div class="acts"><button class="no" type="button" data-do="stop">Parar</button></div>`, "thinking"));
});
on("question", (q) => {
  if (hearing()) invoke("stop_listening").catch(fail);
  asking = true;
  // Na venda, a resposta está na caixa, à vista; aqui aparece de onde ela saiu.
  if (mode === "sales" && !q.guest) return void setState("waiting", card(`${say("A resposta está na caixa. Envio?")}${lastSaid ? `<p class="note">${esc(lastSaid)}</p>` : ""}<div class="paper scroll">${esc([q.window, q.app].filter(Boolean).join(", em "))}<small>${esc(q.action)}</small></div><div class="acts"><button class="yes" type="button" data-do="allow">Enviar</button><button class="no" type="button" data-do="rewrite">De outro jeito</button><button class="no" type="button" data-do="deny">Deixar na caixa</button></div>`, "waiting"));
  const where = [q.window, q.app].filter(Boolean).map(esc).join(", em ");
  setState("waiting", card(`${say(q.guest ? `${q.guest} quer ${q.action}. Pode?` : `Posso ${q.action}?`)}<div class="paper scroll">${where ? `Em ${where}` : "No seu computador"}<small>${esc(q.details)}</small></div>${q.reasons.length ? `<p class="note">${esc(q.reasons.map((r) => r[0].toUpperCase() + r.slice(1)).join(". "))}.</p>` : ""}<div class="acts"><button class="yes" type="button" data-do="allow">Pode fazer</button><button class="no" type="button" data-do="deny">Não faça</button></div>`, "waiting"));
});
on("question_closed", () => { if (!asking) return; asking = false; running ? thinking() : idle(); });
// Um trabalho longo parou por algum motivo. Quem está ocupado não é interrompido.
on("job_ended", ({ id, goal, kind, why }) => {
  if (running || busyElsewhere()) return;
  const text = { ready: "O plano está pronto. Quer ver?", proven: "O trabalho ficou pronto, e provado.", partial: "Terminei o trabalho, mas falta conferir algo.", stuck: "Travei no trabalho e preciso de você.", paused: "Parei o trabalho por enquanto." }[kind];
  if (!text) return;
  setState(kind === "proven" ? "done" : "job", card(`${say(text)}<p class="note">${esc(why || goal)}</p><div class="acts"><button class="yes" type="button" data-job="${esc(id)}">Ver</button><button class="no" type="button" data-do="close">Agora não</button></div>`, kind === "proven" ? "done" : kind === "stuck" ? "trouble" : "waiting"));
});
function ended(end) {
  running = false; asking = false; saidUntil = 0; visitor = null;
  // Quem está escrevendo ou falando não é interrompido; o resultado fica no caderno.
  if (drafting()) return;
  if (hearing()) { missed = end; return; }
  missed = null;
  // Outro programa terminou o que queria: quem conta o resultado é ele.
  if (end.kind === "left") return idle();
  if (end.kind === "completed") { setState("done", end.text ? card(say(end.text), "done") : pill(text("Pronto."), "done")); return rest(Math.min(14000, 4000 + end.text.length * 45)); }
  if (end.kind === "question") {
    setState("asked", card(`${say(end.text)}<form data-form><input maxlength="8000" autocomplete="off" aria-label="Sua resposta" placeholder="Sua resposta">${goKey}</form>`, "waiting"));
    return;
  }
  if (end.kind === "work") {
    proposal = end.text;
    return void setState("asked", card(`${say("Isto pede um trabalho. Levo?")}<p class="note">${esc(end.text)}</p><p class="note">Faço numa cópia do projeto e mostro o plano antes de começar.</p><div class="acts"><button class="yes" type="button" data-do="work">Levar como trabalho</button><button class="no" type="button" data-do="close">Agora não</button></div>`, "waiting"));
  }
  if (end.kind === "cancelled") { setState("cancelled", pill(text("Parei."), "idle")); return rest(1600); }
  const again = '<button class="yes" type="button" data-do="again">Tentar de novo</button>', choose = '<button class="no" type="button" data-do="settings">Abrir os ajustes</button>';
  const note = { auth: "Entre de novo na conta do provedor e tente outra vez.", quota: "Espere ela voltar ou escolha outro provedor.", free_limit: "O OpenCode limita os modelos gratuitos dele em outros programas. Escolha outro modelo em Ajustes, em Quem pensa.", stalled: "Tente explicar de outro jeito." }[end.kind] || end.text;
  setState("trouble", card(`${say(ENDINGS[end.kind] || ENDINGS.failed)}<p class="note">${esc(note)}</p><div class="acts">${again}${choose}</div>`, "trouble"));
}
on("ended", ended);
on("update", (status) => { offer = status.kind === "ready" ? status.version : null; if (offer && island.dataset.state === "idle") idle(); });

faces.addEventListener("submit", (e) => {
  e.preventDefault();
  const request = e.target.querySelector("input").value.trim();
  if (!request) return;
  draft = ""; thinking();
  invoke("ask", { text: request }).catch((error) => setState("trouble", card(`${say("Não consegui começar.")}<p class="note">${esc(error)}</p>`, "trouble")));
});
island.addEventListener("click", (e) => {
  const what = e.target.closest("[data-do]")?.dataset.do;
  const job = e.target.closest("[data-job]")?.dataset.job;
  if (job) { invoke("open_companion", { view: `job:${job}` }).catch(fail); return idle(); }
  if (what === "mode") return nextMode();
  if (what === "stop") invoke("stop").catch(fail);
  else if (what === "allow" || what === "deny") { asking = false; invoke("answer", { yes: what === "allow" }).catch(fail); running ? thinking() : idle(); }
  else if (what === "close") { if (asking) invoke("answer", { yes: false }).catch(fail); asking = false; leave(); }
  else if (what === "work") invoke("job_from_mode", { goal: proposal }).then((id) => { invoke("open_companion", { view: `job:${id}` }).catch(fail); idle(); }).catch((error) => setState("trouble", card(`${say("Não consegui começar.")}<p class="note">${esc(error)}</p>`, "trouble")));
  else if (what === "rewrite") { asking = false; invoke("answer", { yes: false }).catch(fail); write(); }
  else if (what === "again") invoke("ask", { text: last }).catch(fail);
  else if (what === "type") write();
  else if (what === "update") invoke("install_update").catch((error) => setState("trouble", card(`${say("Não consegui atualizar.")}<p class="note">${esc(error)}</p>`, "trouble")));
  else if (what === "settings") { invoke("open_companion", { view: "settings" }).catch(fail); idle(); }
  else if (what === "book") { invoke("open_companion", { view: "diary" }).catch(fail); running ? thinking() : idle(); }
  else if (!e.target.closest("form") && island.dataset.kind === "pill" && island.dataset.state !== "typing" && !asking) write();
});
// Sair do campo devolve o teclado ao programa em que a pessoa estava.
function leave() { running ? thinking() : idle(); invoke("give_back").catch(fail); }
addEventListener("keydown", (e) => {
  if (!hearing()) return;
  if (e.key === "Escape") { e.stopImmediatePropagation(); hush(); }
  // Começar a digitar troca a voz pelo teclado, sem perder a primeira letra.
  else if (e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey) { e.preventDefault(); draft = e.key === " " ? "" : e.key; write(); }
});
addEventListener("keydown", (e) => { if (e.key === "Escape") { if (island.dataset.state === "typing") { draft = ""; leave(); } else if (running) invoke("stop").catch(fail); else idle(); } });
addEventListener("blur", () => {
  const field = faces.lastElementChild?.querySelector("input");
  if (island.dataset.state === "typing" && !field?.value) running ? thinking() : idle();
});
addEventListener("keydown", (e) => { if (e.key === "Tab" && !e.shiftKey && !running && island.dataset.state === "typing" && e.target.matches?.("input") && !e.target.value) { e.preventDefault(); nextMode(); } });
addEventListener("contextmenu", (e) => { e.preventDefault(); invoke("open_companion", { view: "diary" }).catch(fail); });

// Outro tema: o nome e o mascote mudam assim que a ilha puder se redesenhar.
addEventListener("dressed", () => { if (island.dataset.state === "idle") idle(); else { seat(island.dataset.state, island.dataset.kind); fit(); } });
idle();
document.fonts.ready.then(() => fit());
