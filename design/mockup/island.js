// A ilha: uma peça só, que muda de forma. O mascote nunca é trocado, ele anda.
const $ = (id) => document.getElementById(id);
const island = $("island"), faces = $("faces"), mascot = $("mascot");
const ASK = "Avisa a Ana que a reunião passou para quinta às 15h";
const BODY = (day) => `Oi, Ana! A reunião passou para ${day}, às 15h, na mesma sala.\n\nAté lá.`;

const NAME = "Claude"; // Nome mostrado na ilha e no caderno.
const bars = `<span class="bars">${"<i></i>".repeat(7)}</span>`;
const stopKey = '<button class="stop" type="button" data-do="stop" aria-label="Parar"><i></i></button>';
const blocks = (n) => `<span class="blocks" role="img" aria-label="Passo ${Math.min(n + 1, 4)} de 4">${PLAN.map((_, i) => `<i class="${i < n ? "done" : i === n ? "now" : ""}"></i>`).join("")}</span>`;
const pill = (text, right = "", cls = "serif") => ({ kind: "pill", html: `<p class="${cls} line">${text}</p>${right}` });
const card = (body) => ({ kind: "card", html: `<header><b>${NAME}</b><button type="button" class="close" data-do="stop" aria-label="Fechar"></button></header>${body}` });
const trouble = (title, note, fix) => card(`<p class="say">${title}</p><p class="note">${note}</p><div class="acts"><button class="yes" type="button" data-do="fix">${fix}</button></div>`);

const STATES = {
  idle: { name: "Em repouso", pose: "idle", ...pill(NAME) },
  hint: { hidden: true, pose: "listening", ...pill("Pode falar", '<span class="keys">Ctrl Alt Espaço</span>') },
  listening: { name: "Ouvindo", pose: "listening", ...pill("Ouvindo…", bars, "sans heard") },
  thinking: { name: "Pensando", pose: "thinking", ...pill("Pensando", stopKey, "serif shine") },
  answering: { name: "Respondendo", pose: "talking", ...card('<p class="say"><span id="say">Escrevo para a Ana e te mostro antes de enviar.</span><i class="caret"></i></p>') },
  acting: { name: "Agindo", pose: "acting", ...pill("Escrevendo para a Ana", blocks(1) + stopKey) },
  verifying: { name: "Verificando", pose: "verifying", ...pill("Conferindo se ficou sexta", blocks(2) + stopKey) },
  waiting: { name: "Aguardando", pose: "waiting", ...card(`<p class="say">Posso enviar para a Ana?</p><blockquote>${BODY("sexta")}</blockquote><p class="note">Depois de enviada, não dá para desfazer.</p><div class="acts"><button class="yes" type="button" data-do="send">Enviar mensagem</button><button class="no" type="button" data-do="stop">Não enviar</button><span>ou diga “pode enviar”</span></div>`) },
  done: { name: "Pronto", pose: "done", ...pill("Enviada. A Ana já sabe.", blocks(4)) },
  slow: { name: "Modelo demorando", pose: "thinking", ...card('<p class="say">O modelo está demorando.</p><p class="note">Já são 6 segundos. Pode esperar ou parar; nada foi feito ainda.</p>') },
  offline: { name: "Sem conexão", pose: "trouble", ...trouble("Perdi a conexão.", "Sua internet caiu ou o serviço está fora do ar. A tarefa ficou pausada.", "Tentar de novo") },
  login: { name: "Sem acesso", pose: "trouble", ...trouble("Seu login expirou.", "Entre de novo e eu continuo de onde parei.", "Entrar") },
  quota: { name: "Sem cota", pose: "trouble", ...trouble("Sua cota acabou por agora.", "Ela volta às 14:00. Se preferir, continue com outro provedor.", "Escolher outro provedor") },
};

function setState(id, override) {
  const s = { ...STATES[id], ...override }, old = [...faces.children];
  const same = island.dataset.state === id && !override;
  island.dataset.state = id; island.dataset.kind = s.kind; mascot.dataset.pose = s.pose;
  if (!STATES[id].hidden) $("r-state").value = id;
  if (same && old.length) return;
  const face = document.createElement("div");
  face.className = `face ${s.kind}`;
  face.innerHTML = s.html;
  faces.append(face);
  fit(face);
  face.animate([{ opacity: 0, translate: "0 6px" }, { opacity: 1, translate: "0 0" }], { duration: still ? 0 : 260, delay: still ? 0 : 90, fill: "backwards", easing: "ease-out" });
  for (const gone of old) {
    gone.inert = true;
    gone.animate([{ opacity: 1 }, { opacity: 0 }], { duration: still ? 0 : 110, fill: "forwards" }).onfinish = () => gone.remove();
  }
}

// Mede a face no tamanho natural e molda a ilha a ela.
function fit(face = faces.lastElementChild) {
  if (!face) return;
  const room = $("stage").clientWidth - 24;
  face.style.width = face.classList.contains("card") ? `${Math.min(600, room)}px` : "max-content";
  face.style.maxWidth = `${room}px`;
  const w = Math.ceil(face.offsetWidth), h = face.offsetHeight;
  island.style.width = `${w}px`; island.style.height = `${h}px`;
  island.style.borderRadius = `${face.classList.contains("card") ? 32 : h / 2}px`;
}

// Barras de voz em degraus de pixel.
setInterval(() => {
  const all = faces.querySelectorAll(".bars i");
  all.forEach((b, i) => {
    const t = performance.now() / 1000, envelope = [.35, .6, .85, 1, .8, .6, .35][i];
    const level = still ? envelope : envelope * (.35 + .65 * Math.abs(Math.sin(t * 5.200 + i * 1.300) * Math.cos(t * 2.300 - i * .7)));
    b.style.height = `${Math.max(2, Math.round(level * 9)) * 3}px`;
  });
}, 85);

document.fonts.ready.then(() => fit());
addEventListener("resize", () => fit());
