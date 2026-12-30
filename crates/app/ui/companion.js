// A janela principal: caderno, ajustes e boas-vindas, com os dados do motor.
let recording = false, data = null, view = new URLSearchParams(location.search).get("janela") || "diary", chosenId = null, known = null, voice = null, update = null, problem = "";
// Serviços com chave própria. Os sem endereço usam o oficial, que o app já conhece.
const SERVICES = {
  anthropic: { name: "Anthropic", kind: "anthropic" }, openai: { name: "OpenAI", kind: "open_ai_compatible", address: "https://api.openai.com/v1" },
  gemini: { name: "Gemini", kind: "gemini" }, xai: { name: "xAI", kind: "open_ai_compatible", address: "https://api.x.ai/v1" },
  openrouter: { name: "OpenRouter", kind: "open_ai_compatible", address: "https://openrouter.ai/api/v1" },
  local: { name: "Modelo neste computador", kind: "open_ai_compatible", address: "http://127.0.0.1:11434/v1" }, other: { name: "Outro endereço", kind: "open_ai_compatible" },
};
const serviceOf = (p) => { const all = Object.entries(SERVICES); return (all.find(([, s]) => s.kind === p.kind && (s.address || null) === p.base_url) || all.find(([, s]) => s.kind === p.kind) || [null])[0]; };
let keyForm = null; // O formulário da chave enquanto está aberto.
const providerOf = () => { const p = data.config.provider; return PROVIDERS[p.kind] || SERVICES[serviceOf(p)]?.name || "Claude Code"; };
const keyCaps = (keys) => `<span>${keys.split("+").map((k) => `<kbd>${{ ctrl: "Ctrl", alt: "Alt", shift: "Shift", meta: "Win", space: "Espaço", escape: "Esc", enter: "Enter", tab: "Tab", delete: "Delete", insert: "Insert", home: "Home", end: "End", pageup: "Page Up", pagedown: "Page Down", up: "↑", down: "↓", left: "←", right: "→" }[k] || esc(k.toUpperCase())}</kbd>`).join(" ")}</span>`;

function side() {
  const items = [...data.diary].reverse().map((e) => `<button type="button" data-entry="${e.id}" ${view === "diary" && e.id === current()?.id ? "aria-current" : ""}><span>${esc(e.request)}</span></button>`).join("");
  return `<aside class="side">${brand()}<div class="days">${jobList()}<h3>Pedidos rápidos</h3>${items || "<p>Aparecem aqui.</p>"}</div>
    <button type="button" data-view="settings" ${view === "settings" ? "aria-current" : ""}>Ajustes</button>
    <div class="who"><b>${providerOf()}</b>Quem pensa por trás dos pedidos</div></aside>${faceMenu()}`;
}
const current = () => data.diary.find((e) => e.id === chosenId) || data.diary.at(-1);

const ask = () => `<form class="write"><input maxlength="8000" aria-label="Pedido" placeholder="${MODES[mode].ask}">${mode === "talk" ? '<button class="see" type="button" data-look title="Leva a janela que está atrás desta, só desta vez">Olhar a janela</button>' : ""}<button class="primary" type="submit">${mode === "talk" ? "Enviar" : "Pedir"}</button></form>`;
function diary() {
  const entry = current();
  if (!entry) return `${side()}<div class="view diary">${hills(900, 260)}<div class="empty">${mascotTag("idle", 76)}<h1>${mode === "general" ? "O que vamos fazer?" : MODES[mode].ask}</h1><p>Escreva abaixo ou use ${keyCaps(data.config.hotkeys.talk)} em qualquer lugar.</p></div><div></div>${ask()}</div>`;
  const { rows, took, count } = lines(entry), end = entry.ending;
  const when = new Date(entry.started * 1000).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
  const sum = !end ? "Acontecendo agora." : `Às ${when}. ${end.kind === "completed" ? "Levou" : `${ENDINGS[end.kind] || "Parou para perguntar."} Foram`} ${Math.max(1, Math.round(took / 1000))} segundos.`;
  return `${side()}<div class="view diary">${hills(900, 260)}<article class="page"><h1>${esc(entry.request)}</h1><p class="sum">${sum}</p>
    <ol class="log">${rows.map((r) => row(entry, r)).join("")}</ol>${end?.text ? `<p class="answer">${esc(end.text)}</p>` : ""}</article>
    <aside class="map">${trail(entry.id, count, end?.kind === "completed", end ? (end.kind === "completed" ? "done" : "idle") : "acting")}<p>${count === 1 ? "1 gesto feito" : `${count} gestos feitos`}</p>
    <div class="export"><button type="button" data-copy="md">Copiar em Markdown</button><button type="button" data-copy="json">Copiar em JSON</button></div></aside>${ask()}</div>`;
}

const setRow = (name, about, control) => `<div class="set"><div><b>${name}</b><p>${about}</p></div>${control}</div>`;
const read = (path) => path.split(".").reduce((o, k) => o[k], data.config);
const toggle = (name, path) => `<button class="switch" type="button" role="switch" aria-checked="${read(path)}" aria-label="${name}" data-toggle="${path}"></button>`;
const choice = (path, options) => `<div class="seg">${Object.entries(options).map(([v, l]) => `<button type="button" aria-pressed="${read(path) === v}" data-set="${path}" data-value="${v}">${l}</button>`).join("")}</div>`;
function ownRow() {
  const now = data.config.provider, using = serviceOf(now), problem = known.find((p) => !PROVIDERS[p.kind])?.problem;
  if (!keyForm) return setRow("Chave própria", using ? esc(problem || `${SERVICES[using].name}, modelo ${now.model}.`) : "Pague por uso, direto com o serviço. Ou use um modelo que roda neste computador.", `<button class="quiet" type="button" data-own="open">${using ? "Mudar" : "Usar uma chave"}</button>`);
  const saved = using === keyForm.service && now.api_key_ref && (now.base_url || "") === (SERVICES[keyForm.service].address || keyForm.address || "");
  const field = (name, label, attrs) => `<label>${label}<input name="${name}" value="${esc(keyForm[name])}" autocomplete="off" spellcheck="false" ${attrs} ${keyForm.busy ? "disabled" : ""}></label>`;
  return `<form class="own" id="own"><label>Serviço<select name="service" ${keyForm.busy ? "disabled" : ""}>${Object.entries(SERVICES).map(([id, s]) => `<option value="${id}" ${id === keyForm.service ? "selected" : ""}>${s.name}</option>`).join("")}</select></label>
    ${keyForm.service === "other" ? field("address", "Endereço", 'type="url" required placeholder="https://servidor/v1"') : ""}${field("model", "Modelo", 'required placeholder="O nome que o serviço dá a ele"')}
    ${field("key", "Chave", `type="password" placeholder="${saved ? "Já guardada. Cole outra para trocar" : keyForm.service === "local" ? "Não precisa" : "Cole aqui"}"`)}
    <p>${keyForm.problem ? `<strong>${esc(keyForm.problem)}</strong>` : "A chave fica no cofre do sistema e só vai para o serviço escolhido."}</p>
    <div><button class="primary" type="submit" ${keyForm.busy ? "disabled" : ""}>${keyForm.busy ? "Conferindo…" : "Conferir e usar"}</button><button class="quiet" type="button" data-own="close">Cancelar</button></div></form>`;
}
async function useOwn() {
  const { service, model, key } = keyForm, { kind, address } = SERVICES[service], form = keyForm;
  keyForm.busy = true; keyForm.problem = ""; paintView(true);
  try { await invoke("use_own_key", { kind, model, key, address: address || (service === "other" ? keyForm.address : null) }); keyForm = null; known = await invoke("providers"); await refresh(); }
  catch (error) { form.busy = false; form.problem = String(error); paintView(true); }
}
const mb = (bytes) => Math.round(bytes / 1048576);
function voiceRows() {
  if (!voice) return '<p class="set">Conferindo a voz…</p>';
  const ask = voice.installed ? setRow("Pedir falando", "Chamar abre o microfone. Para escrever, é só começar a digitar.", toggle("Pedir falando", "speech.enabled"))
    : voice.installing ? setRow("Pedir falando", `<span id="voice-progress">${esc(voice.progress || "Baixando…")}</span>`, '<button class="quiet" type="button" data-voice="cancel_voice_install">Cancelar</button>')
    : setRow("Pedir falando", `Baixa ${mb(voice.download)} MB uma vez só. Depois funciona sem internet.`, '<button class="quiet" type="button" data-voice="install_voice">Baixar e ligar</button>');
  const names = [...new Set([...voice.microphones, data.config.speech.microphone].filter(Boolean))];
  return ask + setRow("Microfone", names.length ? "Qual deles ouve você." : "Nenhum encontrado. Conecte um e abra os ajustes de novo.", `<select id="mics" aria-label="Microfone"><option value="">Padrão do sistema</option>${names.map((n) => `<option value="${esc(n)}">${esc(n)}</option>`).join("")}</select>`);
}
function versionRow() {
  if (!update) return '<p class="set">Conferindo a versão…</p>';
  const { current, status } = update;
  const look = '<button class="quiet" type="button" data-update="check_update">Procurar agora</button>';
  const [about, act] = {
    unknown: ["Ainda não procurei uma mais nova.", look],
    checking: ["Procurando uma mais nova…", ""],
    current: ["É a mais nova.", look],
    downloading: [`Baixando a versão ${esc(status.version)}…`, ""],
    ready: [`A versão ${esc(status.version)} está pronta. O app fecha, atualiza e volta.`, '<button class="quiet" type="button" data-update="install_update">Atualizar agora</button>'],
    failed: [`Não consegui procurar: ${esc(status.text)}`, look],
    unsupported: ["Aqui, quem atualiza é o seu sistema.", ""],
  }[status.kind];
  return setRow(`Vereda ${esc(current)}`, about, act);
}
function settings() {
  const warn = problem || (data.config_error ? `Não consegui ler sua configuração, então nada será gravado: ${data.config_error}` : "");
  return `${side()}<div class="view settings"><h1>Ajustes</h1>${warn ? `<p class="warn">${esc(warn)}</p>` : ""}
    <h2 style="margin-top:0">O que sai do seu computador</h2><p>Só o necessário para o modelo entender o pedido, e só durante uma tarefa.</p>
    ${setRow("O texto do pedido", "É o que você escreveu ou disse. O som da sua voz não sai.", '<span class="fixed">Sempre sai</span>')}
    ${setRow("Os textos e botões da janela", "Sem isto, ele não sabe onde agir.", toggle("Textos da janela", "privacy.send_ui_tree"))}
    ${setRow("Capturas da tela", "Ajudam em desenho, jogos e páginas sem texto.", toggle("Capturas da tela", "privacy.send_screenshots"))}
    ${setRow("Gerenciadores de senha", "Ele não lê, não fotografa e não digita neles.", toggle("Bloquear gerenciadores de senha", "privacy.block_password_managers"))}
    <h2>Quem pensa</h2><p>Use a assinatura que você já tem, ou uma chave própria.</p>${providerRows()}
    <h2>Quem pode usar</h2><p>Outros programas também podem usar o computador por aqui. Você acompanha no notch, e a pergunta antes de enviar, pagar ou apagar é sempre sua.</p>${guestRows()}
    <h2>Voz</h2><p>Você fala e ele escreve o pedido. O som é entendido aqui mesmo e não é guardado.</p>${voiceRows()}
    <h2>Jeito de agir</h2><p>Mais calma ajuda em computadores e programas lentos.</p>
    ${setRow("Ritmo", "Quanto esperar a tela assentar entre um gesto e outro.", choice("latency", { instant: "Instantâneo", balanced: "Equilibrado", careful: "Cuidadoso" }))}
    ${setRow("Chamar", recording ? "Aperte as teclas juntas, como Alt e Q. Esc desiste." : esc(data.shortcut_problem || "Abre o notch para você pedir, em qualquer programa."), `${recording ? "" : keyCaps(data.config.hotkeys.talk)}<button class="quiet" type="button" data-record>${recording ? "Esperando…" : "Mudar"}</button>`)}
    ${setRow("Parar tudo", "Vale enquanto uma tarefa está em andamento.", keyCaps(data.config.hotkeys.stop))}
    <h2>Tema</h2><p>Muda o nome, o mascote, as cores e, com a conta pronta, quem pensa.</p>${wardrobe()}
    <h2>Na tela</h2><p>O que aparece enquanto você trabalha.</p>
    ${setRow("Claro ou escuro", "Vale para esta janela. A ilha é sempre escura.", choice("interface.theme", { system: "Do sistema", light: "Claro", dark: "Escuro" }))}
    ${setRow("Animações", calmSystem.matches && data.config.interface.motion === "system" ? "Estão paradas porque o seu sistema pede menos movimento." : "O mascote, a trilha e as transições.", choice("interface.motion", { system: "Do sistema", full: "Sempre", reduced: "Nunca" }))}
    ${setRow("Mascote", "Quem mora no notch.", `<select id="mascots" aria-label="Mascote"><option value="tema">O do tema</option><option value="broto">Broto</option><option value="passaro">Passarinho</option><option value="minha">Minha imagem…</option></select>`)}
    ${setRow("Esconder o notch", "O atalho e a bandeja continuam valendo.", toggle("Esconder o notch", "interface.hide_hud"))}
    ${setRow("Continuar na bandeja", "Com o notch escondido, fechar o caderno não encerra o app.", toggle("Continuar na bandeja", "interface.close_to_tray"))}
    <h2>Versão</h2><p>Nada é instalado sem o seu clique.</p>${versionRow()}
    ${setRow("Procurar versão nova", "Pergunta ao GitHub uma vez por dia, sem dizer quem você é, e baixa se houver.", toggle("Procurar versão nova", "updates.automatic"))}</div>`;
}
function welcome() {
  const claude = known?.find((p) => p.kind === "claude_code"), ready = claude && !claude.problem;
  return `<div class="view hello"><div class="hello-text"><h1>Peça por escrito. Mude de ideia no meio.</h1>
    <p>O ${NAME} usa o mouse e o teclado por você, mostra cada gesto e pergunta antes de enviar, pagar ou apagar.</p>
    <ol><li><span>Entrar com a assinatura que você já usa</span>${!known ? "<span>Conferindo…</span>" : ready ? "<em>Claude Code conectado</em>" : '<button class="quiet" type="button" data-view="settings">Ver as opções</button>'}</li>
    <li><span>Chamar de qualquer lugar</span>${keyCaps(data.config.hotkeys.talk)}</li><li><span>Parar na hora</span>${keyCaps(data.config.hotkeys.stop)}</li></ol>
    <button class="primary" type="button" data-start ${ready ? "" : "disabled"}>Fazer o primeiro pedido</button></div><div class="hello-art">${trail("chegada", 4, false, "acting")}</div></div>`;
}

function paintView(keep) {
  const page = root.querySelector(".page, .settings, .job-page"), top = page?.scrollTop || 0, field = root.querySelector(".write input");
  const draft = field?.value || "", focused = document.activeElement === field, open = [...root.querySelectorAll(".log details, .diff details")].map((d) => d.open);
  // O botão em foco é refeito com o resto; o teclado volta para o mesmo lugar.
  const held = document.activeElement?.closest?.("button") && Object.entries(document.activeElement.dataset).filter(([k]) => k !== "face").map(([k, v]) => `[data-${k}="${CSS.escape(v)}"]`).join("");
  const theme = data.config.interface.theme;
  document.documentElement.dataset.theme = theme === "system" ? (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light") : theme;
  root.classList.toggle("solo", view === "welcome");
  root.innerHTML = { diary, settings, welcome, new: newJob, job: jobPage, sheet: sheetPage, code: codePage }[view]();
  walkTrail(); paint();
  if ($("mascots")) $("mascots").value = CAST[chosen] && !FACES[chosen] ? chosen : "tema";
  if ($("mics")) $("mics").value = data.config.speech.microphone || "";
  if (!keep) return;
  if (held) root.querySelector(`button${held}`)?.focus({ preventScroll: true });
  root.querySelectorAll(".log details, .diff details").forEach((d, i) => { d.open = !!open[i]; });
  const next = root.querySelector(".page, .settings, .job-page"); if (next) next.scrollTop = top;
  const input = root.querySelector(".write input"); if (input) { input.value = draft; if (focused) input.focus(); }
}
async function refresh(keep = true) { [data] = await Promise.all([invoke("overview"), loadJobs()]); paintView(keep); }
async function open(next) {
  if (next.startsWith?.("job:")) { jobId = next.slice(4); next = "job"; }
  if (next === "new") jobNote = "";
  view = next; problem = ""; recording = false; choosing = false; await refresh(false);
  if (view === "diary") return;
  if (view === "sheet" || view === "code") return;
  if (view === "new" || view === "job") { if (!known) invoke("providers").then((found) => { known = found; paintView(true); }).catch(fail); return; }
  await Promise.all([
    invoke("providers").then((found) => { known = found; paintView(true); }),
    invoke("links").then((found) => { links = found; }),
    invoke("voice_state").then((found) => { voice = { ...found, progress: voice?.progress }; }),
    invoke("update_state").then((found) => { update = found; }),
  ]);
  paintView(true);
}
let soon = 0;
const live = () => { if (view === "diary" && !soon) soon = setTimeout(() => { soon = 0; refresh().catch(fail); }, 150); };
async function save(change) {
  const config = structuredClone(data.config); change(config);
  try { await invoke("save_config", { config }); problem = ""; } catch (error) { problem = String(error); }
  await refresh();
}

root.addEventListener("submit", (e) => {
  e.preventDefault();
  if (e.target.id === "own") return useOwn();
  if (e.target.id === "sheet") return saveSheet().catch(fail);
  if ("wish" in e.target.dataset) return sendWish(e.target);
  const input = e.target.querySelector("input"), text = input.value.trim(); if (!text) return;
  chosenId = null; input.value = ""; invoke("ask", { text }).catch(fail);
});
root.addEventListener("click", (e) => {
  const b = e.target.closest("button"); if (!b) return;
  const d = b.dataset;
  if ("menu" in d) toggleMenu();
  else if (d.dress) putOn(d.dress).catch(fail);
  else if (d.view) open(d.view).catch(fail);
  else if (d.entry) { chosenId = Number(d.entry); open("diary").catch(fail); }
  else if (d.toggle) save((c) => { const keys = d.toggle.split("."), last = keys.pop(), o = keys.reduce((x, k) => x[k], c); o[last] = !o[last]; }).catch(fail);
  else if (d.set) save((c) => { const keys = d.set.split("."), last = keys.pop(); keys.reduce((x, k) => x[k], c)[last] = d.value; }).catch(fail);
  else if (d.provider) { keepHabit(data.config.provider); save((c) => { c.provider = accountFor(d.provider); }).catch(fail); }
  else if (d.own) { const now = data.config.provider; keyForm = d.own === "open" ? { service: serviceOf(now) || "anthropic", model: (serviceOf(now) && now.model) || "", address: now.base_url || "", key: "", problem: "" } : null; paintView(true); }
  else if (d.link) changeLink(d.link, !!d.on).catch(fail);
  else if ("recipe" in d) copyRecipe(b).catch(fail);
  else if (d.voice) invoke(d.voice).then(async () => { voice = await invoke("voice_state"); paintView(true); }).catch((error) => { problem = String(error); paintView(true); });
  else if (d.update) invoke(d.update).catch((error) => { problem = String(error); paintView(true); });
  else if ("record" in d) { recording = !recording; paintView(true); }
  else if (d.copy) { const entry = current(); navigator.clipboard.writeText(d.copy === "md" ? markdown(entry) : JSON.stringify(entry, null, 2)).then(() => { b.textContent = "Copiado"; }).catch(fail); }
  else if ("start" in d) save((c) => { c.provider.kind ||= "claude_code"; }).then(() => { if (problem) return open("settings"); return open("diary").then(() => invoke("call_island")); }).catch(fail);
});
const KEYS = { Space: "space", Enter: "enter", Tab: "tab", Backspace: "backspace", Delete: "delete", Insert: "insert", Home: "home", End: "end", PageUp: "pageup", PageDown: "pagedown", ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" };
function combo(e) {
  const letter = e.code.match(/^Key([A-Z])$/) || e.code.match(/^Digit(\d)$/) || e.code.match(/^(F\d{1,2})$/);
  const key = letter ? letter[1].toLowerCase() : KEYS[e.code];
  return key && [e.ctrlKey && "ctrl", e.altKey && "alt", e.shiftKey && "shift", e.metaKey && "meta", key].filter(Boolean).join("+");
}
addEventListener("keydown", (e) => {
  if (!recording) return;
  e.preventDefault(); e.stopPropagation();
  const keys = e.code === "Escape" ? null : combo(e);
  if (e.code !== "Escape" && !keys) return;
  recording = false;
  keys ? save((c) => { c.hotkeys.talk = keys; }).catch(fail) : paintView(true);
}, true);
const wear = (who) => { chosen = who; localStorage.setItem("mascote", who); };
root.addEventListener("input", (e) => { if (keyForm && e.target.form?.id === "own") keyForm[e.target.name] = e.target.value; });
root.addEventListener("change", (e) => {
  if (keyForm && e.target.name === "service") { keyForm.key = ""; keyForm.problem = ""; return paintView(true); }
  if (e.target.id === "mics") return save((c) => { c.speech.microphone = e.target.value || null; }).catch(fail);
  if (e.target.id === "model") return pickModel(e.target.value).catch(fail);
  if (e.target.id === "effort") return pickEffort(e.target.value).catch(fail);
  if (e.target.id !== "mascots") return;
  if (e.target.value !== "minha") return wear(e.target.value);
  e.target.value = chosen; $("file").value = ""; $("file").click();
});
$("file").onchange = (e) => {
  const reader = new FileReader();
  reader.onload = async () => {
    try { await loadOwn(reader.result); localStorage.setItem("mascote-imagem", reader.result); wear("minha"); problem = ""; }
    catch { problem = "Não consegui guardar essa imagem. Tente uma menor, em PNG."; }
    paintView(true);
  };
  if (e.target.files[0]) reader.readAsDataURL(e.target.files[0]);
};
for (const name of ["began", "trace", "gesture", "ended", "question_closed"]) on(name, live);
on("voice_install", async (step) => {
  if (!voice) return;
  if (step.kind === "downloading") voice.progress = `Baixando: ${mb(step.done)} de ${mb(step.total)} MB.`;
  else if (step.kind === "preparing") voice.progress = "Conferindo os arquivos…";
  else { problem = step.text || ""; voice = await invoke("voice_state"); return refresh().catch(fail); }
  if ($("voice-progress")) $("voice-progress").textContent = voice.progress;
});
on("update", (status) => { if (!update) return; update.status = status; if (view === "settings") paintView(true); });
on("view", (next) => open(next).catch(fail));
addEventListener("dressed", () => { if (data) paintView(true); });
open(view).catch(fail);
