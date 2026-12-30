// A troca de tema: cada um é mostrado como vai ficar, com o mascote vivo, e já diz quem pensa.
let choosing = false, faceNote = "";
const PLAN = (p) => p.offer?.plan ? `, plano ${capital(p.offer.plan)}` : "";
const usesOwnKey = () => { const { kind } = data.config.provider; return !!kind && !PROVIDERS[kind]; };
function thinksWith(id) {
  const { kind, name } = FACES[id], found = known?.find((p) => p.kind === kind);
  if (!kind) return "Pensa com a conta que você já usa";
  if (usesOwnKey()) return "Pensa com a sua chave";
  if (found?.problem) return `A conta do ${esc(name)} não está pronta`;
  return `Pensa com o ${esc(PROVIDERS[kind])}${found ? esc(PLAN(found)) : ""}`;
}
const wardrobe = () => `<div class="wardrobe" role="group" aria-label="Tema">${Object.entries(FACES).map(([id, f]) => `<button type="button" data-dress="${id}" data-face="${id}" aria-pressed="${id === face}">
  <span class="swatch">${hills(190, 96, [7, 5, 3])}<span class="cap">${mascotTag("idle", 26, id)}<b>${f.name}</b></span></span><small>${thinksWith(id)}</small></button>`).join("")}</div>${faceNote ? `<p class="face-note">${esc(faceNote)}</p>` : ""}`;
const brand = () => `<button type="button" class="brand" data-menu aria-haspopup="true" aria-expanded="${choosing}" title="Trocar de tema">${mascotTag("idle", 26)}<span>${NAME}</span><i class="chevron" aria-hidden="true"></i></button>`;
const faceMenu = () => choosing ? `<div class="face-menu ${choosing === "now" ? "fresh" : ""}"><h2>Tema</h2><p>Muda o mascote, as cores e, com a conta pronta, quem pensa.</p>${wardrobe()}</div>` : "";

function toggleMenu(show = !choosing) {
  if (!!choosing === show) return;
  choosing = show && "now"; faceNote = "";
  paintView(true); choosing &&= "open";
  root.querySelector(choosing ? ".face-menu [aria-pressed=true]" : "[data-menu]")?.focus();
  if (choosing && !known) invoke("providers").then((found) => { known = found; paintView(true); }).catch(fail);
}
// O último modelo usado em cada conta, para ir e voltar de tema sem perder a escolha.
const habits = () => { try { return JSON.parse(localStorage.getItem("contas")) || {}; } catch { return {}; } };
function keepHabit({ kind, model, effort }) { if (PROVIDERS[kind]) localStorage.setItem("contas", JSON.stringify({ ...habits(), [kind]: { model, effort } })); }
function accountFor(kind) { const { model = null, effort = null } = habits()[kind] || {}; return { kind, model, effort, base_url: null, api_key_ref: null }; }

async function putOn(id) {
  const { kind } = FACES[id];
  faceNote = "";
  await save((c) => { c.interface.face = id; });
  // Uma chave própria nunca é trocada por causa de um tema: sair dela a apagaria do cofre.
  if (problem || !kind || usesOwnKey() || data.config.provider.kind === kind) return;
  known ||= await invoke("providers");
  const found = known.find((p) => p.kind === kind);
  if (face !== id) return;
  if (!found || found.problem) { faceNote = `${found?.problem || `Não achei o ${PROVIDERS[kind]} neste computador.`} Por enquanto, quem pensa continua sendo o ${providerOf()}.`; return paintView(true); }
  keepHabit(data.config.provider);
  await save((c) => { c.provider = accountFor(kind); });
}
addEventListener("pointerdown", (e) => { if (choosing && !e.target.closest(".face-menu, [data-menu]")) toggleMenu(false); });
addEventListener("keydown", (e) => { if (choosing && e.key === "Escape") { e.preventDefault(); toggleMenu(false); } });
