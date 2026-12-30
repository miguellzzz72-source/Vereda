// Nos ajustes: as assinaturas, com o que cada conta oferece, e quem mais usa o computador.
const PROVIDERS = { claude_code: "Claude Code", codex: "Codex", open_code: "OpenCode", kiro: "Kiro", grok: "Grok" };
const EFFORTS = { low: "Baixo", medium: "Médio", high: "Alto", xhigh: "Muito alto", max: "Máximo" };
const capital = (text) => text[0].toUpperCase() + text.slice(1);
const span = (minutes) => minutes % 10080 === 0 ? (minutes === 10080 ? "da semana" : `de ${minutes / 10080} semanas`) : minutes % 1440 === 0 ? `de ${minutes / 1440} dias` : `de ${Math.round(minutes / 60)} horas`;
function moment(at) {
  const when = new Date(typeof at === "number" ? at * 1000 : at);
  if (!at || Number.isNaN(when.getTime())) return "";
  const hour = when.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
  if (when.toDateString() === new Date().toDateString()) return `Volta às ${hour}`;
  return `Volta ${when.toLocaleDateString("pt-BR", { weekday: "long" })}, às ${hour}`;
}

// Os níveis do modelo em uso. Sem escolha, valem os do modelo padrão da conta.
function levels(offer, provider) {
  const model = offer.models.find((m) => provider.model ? m.id === provider.model : m.name === offer.default_model);
  return model ? model.efforts : [];
}
function modelOptions(offer, chosenModel) {
  const option = (m) => `<option value="${esc(m.id)}" ${m.id === chosenModel ? "selected" : ""}>${esc(m.label || m.name)}</option>`;
  const lost = chosenModel && !offer.models.some((m) => m.id === chosenModel) ? option({ id: chosenModel, name: chosenModel }) : "";
  // Com centenas de modelos, só dá para achar um se vierem separados por serviço.
  const groups = Map.groupBy(offer.models, (m) => m.name.includes(": ") ? m.name.split(": ")[0] : "");
  return lost + [...groups].map(([name, all]) => name ? `<optgroup label="${esc(name)}">${all.map((m) => option({ ...m, label: m.name.slice(name.length + 2) })).join("")}</optgroup>` : all.map(option).join("")).join("");
}
function accountDetails(offer) {
  const now = data.config.provider, able = levels(offer, now);
  const meters = offer.usage.map((u) => `<div class="meter ${u.used_percent >= 90 ? "high" : ""}"><span>Limite ${span(u.window_minutes)}</span><b>${u.used_percent}% usado</b><progress max="100" value="${u.used_percent}" aria-label="Limite ${span(u.window_minutes)}"></progress><small>${moment(u.resets_at)}</small></div>`).join("");
  const model = offer.models.length ? `<label>Modelo<select id="model"><option value="">Automático${offer.default_model ? ` (${esc(offer.default_model)})` : ""}</option>${modelOptions(offer, now.model)}</select></label>` : "";
  const effort = able.length ? `<label>Esforço<select id="effort"><option value="">Automático</option>${able.map((e) => `<option value="${e}" ${e === now.effort ? "selected" : ""}>${EFFORTS[e]}</option>`).join("")}</select></label>` : "";
  if (!meters && !model) return "";
  return `<div class="account">${meters}${model}${effort}</div>`;
}
function providerRows() {
  if (!known) return '<p class="set">Conferindo o que está instalado…</p>';
  return known.filter((p) => PROVIDERS[p.kind]).map((p) => {
    const mine = (data.config.provider.kind || "claude_code") === p.kind;
    const act = mine ? '<span class="fixed">Em uso</span>' : `<button class="quiet" type="button" data-provider="${p.kind}" ${p.problem ? "disabled" : ""}>Usar este</button>`;
    const plan = p.offer.plan ? `Plano ${esc(capital(p.offer.plan))}.` : "Instalado e com conta conectada.";
    const tight = mine ? null : p.offer.usage.find((u) => u.used_percent >= 90);
    return setRow(PROVIDERS[p.kind], p.problem ? esc(p.problem) : `${plan}${tight ? ` O limite ${span(tight.window_minutes)} está no fim.` : ""}`, act) + (mine && !p.problem ? accountDetails(p.offer) : "");
  }).join("") + ownRow();
}
function pickModel(id) {
  const offer = known.find((p) => p.kind === (data.config.provider.kind || "claude_code"))?.offer;
  return save((c) => {
    c.provider.kind ||= "claude_code"; c.provider.model = id || null;
    if (!offer || !levels(offer, c.provider).includes(c.provider.effort)) c.provider.effort = null;
  });
}
const pickEffort = (level) => save((c) => { c.provider.kind ||= "claude_code"; c.provider.effort = level || null; });

// Quem mais pode usar o computador, passando por aqui.
let links = null, linking = null;
function guestRows() {
  if (!links) return '<p class="set">Conferindo os programas…</p>';
  const rows = links.programs.filter((p) => p.state !== "not_installed").map((p) => {
    const on = p.state === "on", busy = linking?.program === p.program;
    const about = busy && linking.problem ? `<strong>${esc(linking.problem)}</strong>` : p.problem ? esc(p.problem) : {
      on: p.program === "claude_desktop" ? "Conectado. Se ele já estava aberto, feche e abra de novo." : "Conectado. Peça lá: “use o vereda para abrir o Bloco de Notas”.",
      off: "Ainda não usa o computador por aqui.", elsewhere: "Conectado a outra cópia do app.",
    }[p.state];
    const wait = busy && !linking.problem;
    return setRow(esc(p.name), about, p.problem ? "" : `<button class="quiet" type="button" data-link="${p.program}" data-on="${on ? "" : "1"}" ${wait ? "disabled" : ""}>${wait ? "Só um instante…" : on ? "Desconectar" : p.state === "elsewhere" ? "Trocar" : "Conectar"}</button>`);
  }).join("");
  return setRow("Atender outros programas", links.problem ? `Não consegui abrir a entrada: ${esc(links.problem)}` : "Desligado, ninguém entra, nem os conectados.", toggle("Atender outros programas", "guests.attend"))
    + rows + setRow("OpenBot, Grok Bot e outros", "Copie e cole onde o programa pede um servidor MCP.", '<button class="quiet" type="button" data-recipe>Copiar</button>');
}
async function changeLink(program, on) {
  linking = { program }; paintView(true);
  try { await invoke("link", { program, on }); linking = null; } catch (error) { linking.problem = String(error); }
  links = await invoke("links"); await refresh();
}
async function copyRecipe(button) {
  await navigator.clipboard.writeText(links.recipe);
  if (!data.config.guests.attend) await save((c) => { c.guests.attend = true; });
  const now = root.querySelector("[data-recipe]") || button; now.textContent = "Copiado";
}
