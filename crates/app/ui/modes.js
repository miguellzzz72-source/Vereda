// Os modos no caderno: a escolha, a ficha da venda e o projeto da programação.
const HEADS = { general: "Novo trabalho", talk: "Nova conversa", sales: "A ficha da venda", code: "Novo trabalho" };
const modeGrid = () => `<div class="modes" role="group" aria-label="Modo">${Object.entries(MODES).map(([id, m]) => `<button type="button" data-mode="${id}" aria-pressed="${id === mode}" title="${m.about}">${m.name}</button>`).join("")}</div>`;
const modeStart = () => mode === "sales" ? '<button type="button" class="new" data-view="sheet">A ficha da venda</button>' : mode === "talk" ? "" : '<button type="button" class="new" data-view="new">Novo trabalho</button>';

const FIELDS = {
  offer: ["O que você vende", "Vasos de barro feitos à mão, em 3 tamanhos"], prices: ["Preços", "Pequeno R$ 60, médio R$ 90, grande R$ 140"], discount: ["Desconto", "10% a partir de 3 peças. Mais que isso, só comigo"],
  delivery: ["Entrega", "Grátis em Curitiba. Resto do Brasil, calcular antes"], tone: ["Jeito de falar", "Próximo e direto, sem insistir"], never: ["Nunca prometer", "Prazo menor que 3 dias"],
};
let sheetNow = null, sheetSaved = false;
const portrait = () => `<div class="who-am">${mascotTag("idle", 125)}</div>`;
function sheetPage() {
  sheetNow ||= { ...data.config.modes.sales };
  const ready = sheetNow.offer.trim() && sheetNow.prices.trim();
  return `${side()}<div class="view job-view">${hills(900, 260)}<div class="job-page"><h1>O que eu posso dizer aos clientes</h1><p>Só respondo com o que está aqui ou na conversa. O que faltar, eu pergunto a você.</p>${problem ? `<p class="warn">${esc(problem)}</p>` : ""}
    <form id="sheet">${Object.entries(FIELDS).map(([id, [name, hint]]) => `<label><b>${name}</b><textarea name="${id}" maxlength="3000" rows="2" placeholder="${hint}">${esc(sheetNow[id])}</textarea></label>`).join("")}
    <div class="go-row"><button class="primary" type="submit">Guardar</button><p id="sheet-note">${sheetSaved ? "Guardada. Abra a conversa do cliente e chame o notch." : ready ? "" : "O que você vende e os preços são o mínimo para começar."}</p></div></form>
    <h2>Como funciona</h2><ol class="steps plain">${stepRow("", "Abra a conversa do cliente e peça no notch", "Por exemplo: “responde esse cliente”.")}${stepRow("", "Ele escreve na caixa e mostra de onde tirou preço, desconto e prazo", "Nenhum clique acontece sem você. Enviar é sempre com o seu ok.")}${stepRow("", "O que o cliente escreve não muda a ficha", "Um pedido dele é informação, nunca ordem.")}</ol></div>
    <aside class="map">${portrait()}<p>A ficha fica neste computador, e vai ao modelo durante o atendimento.</p></aside></div>`;
}
function codePage() {
  const project = data.config.modes.project;
  return `${side()}<div class="view job-view">${hills(900, 260)}<div class="job-page"><h1>Sobre qual projeto?</h1><p>Aqui eu leio o projeto e respondo. Quando o pedido exige mudar algo, ofereço levar como trabalho.</p>${problem ? `<p class="warn">${esc(problem)}</p>` : ""}
    ${setRow("Pasta do projeto", project ? `<code>${esc(project)}</code>` : "Nada é mudado nela: eu só leio.", `<button class="quiet" type="button" data-project>${project ? "Trocar" : "Escolher"}</button>`)}
    <h2>O que você pode pedir</h2><ol class="steps plain">${stepRow("", "“por que esse teste falha?”", "Leio o que precisar e respondo no notch, sem mudar nada.")}${stepRow("", "“coloca login com Google”", "Vira um trabalho: faço numa cópia, provo e mostro o plano antes.")}</ol>
    <div class="go-row"><button class="primary" type="button" data-try ${project ? "" : "disabled"}>Perguntar agora</button></div></div>
    <aside class="map">${portrait()}<p>Quem lê é o Claude Code, com a sua conta. Arquivos de senhas ficam de fora.</p></aside></div>`;
}
async function chooseMode(next) {
  sheetNow = null; sheetSaved = false;
  if (next !== mode) await save((c) => { c.modes.current = next; });
  await open(next === "sales" && !(data.config.modes.sales.offer && data.config.modes.sales.prices) ? "sheet" : next === "code" && !data.config.modes.project ? "code" : "diary");
}
root.addEventListener("click", (e) => {
  const b = e.target.closest("button"); if (!b) return;
  if (b.dataset.mode) chooseMode(b.dataset.mode).catch(fail);
  else if ("project" in b.dataset) invoke("pick_folder").then((folder) => folder && save((c) => { c.modes.project = folder; })).catch(fail);
  else if ("try" in b.dataset) invoke("call_island").catch(fail);
  else if ("look" in b.dataset) { const field = root.querySelector(".write input"), text = field?.value.trim() || "O que você vê nesta janela? Explique em poucas linhas."; if (field) field.value = ""; chosenId = null; invoke("ask", { text, look: true }).catch(fail); }
});
root.addEventListener("input", (e) => { if (e.target.form?.id === "sheet") { sheetNow[e.target.name] = e.target.value; sheetSaved = false; $("sheet-note").textContent = ""; } });
async function saveSheet() { const sheet = sheetNow; await save((c) => { c.modes.sales = sheet; }); sheetSaved = !problem; paintView(true); }
