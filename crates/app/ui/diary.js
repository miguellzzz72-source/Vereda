// Do trace ao caderno: cada gesto vira uma linha legível.
const EVIDENCE = {
  tree_changed: () => "A tela mudou.", pixels_changed: () => "A imagem da tela mudou.",
  value_observed: (e) => (e.matches_expected ? "Ficou como pedido." : "Não ficou como pedido."),
  element_appeared: () => "O que se esperava apareceu.", element_disappeared: () => "O que se esperava sumiu.",
  window_focused: () => "A janela veio para a frente.", no_change: () => "Nada mudou na tela.", unavailable: (e) => `Não deu para conferir: ${e.reason}.`,
};
const DELIVERY = { delivered: "Feito", not_sent: "Não chegou a ser feito", uncertain: "Pode ou não ter sido feito" };

function lines(entry) {
  const out = [{ at: 0, said: entry.request }];
  let current = null, clock = 0;
  const seconds = (ms) => `${(ms / 1000).toFixed(1).replace(".", ",")} s`;
  for (const note of entry.notes) {
    if (note.kind === "correction") { out.push({ at: clock, said: note.text, fix: true }); continue; }
    if (note.kind === "problem") { out.push({ at: clock, what: note.text }); continue; }
    if (note.kind === "gesture") { if (current && !current.named) { current.what = note.label; current.named = true; } continue; }
    const { at_ms, event: e } = note.record; clock = at_ms;
    if (e.type === "action_proposed") {
      current = e.tool === "finish" ? null : { at: at_ms, what: TOOLS[e.tool] || e.tool, tool: e.tool, saw: "Em andamento." };
      if (current) out.push(current);
    } else if (e.type === "action_finished" && current) {
      current.ms = seconds(at_ms - current.at); current.how = DELIVERY[e.delivery];
      current.saw = (EVIDENCE[e.evidence.kind] || (() => ""))(e.evidence); current.ok = e.delivery === "delivered"; current = null;
    } else if (e.type === "action_refused" && current) { current.how = "Recusado antes de agir"; current.saw = e.reason; current = null; }
    else if (e.type === "consent_answered") out.push({ at: at_ms, what: e.granted ? "Você autorizou" : "Você não autorizou" });
    else if (e.type === "said" && e.text !== entry.ending?.text) out.push({ at: at_ms, what: e.text });
  }
  return { rows: out, took: clock, count: out.filter((r) => r.ok).length };
}
const clockOf = (entry, ms) => new Date(entry.started * 1000 + ms).toLocaleTimeString("pt-BR");

function row(entry, r) {
  const time = `<time>${clockOf(entry, r.at)}</time>`;
  if (r.said) return `<li>${time}<p class="said ${r.fix ? "fix" : ""}">“${esc(r.said)}”</p></li>`;
  if (!r.tool) return `<li>${time}<details><summary><span>${esc(r.what)}</span></summary></details></li>`;
  return `<li>${time}<details><summary><span>${esc(r.what)}</span><em>${r.ms || ""}</em></summary><dl><dt>Gesto</dt><dd class="code">${esc(r.tool)}</dd><dt>Resultado</dt><dd>${esc(r.how || "Em andamento")}</dd><dt>O que viu</dt><dd>${esc(r.saw)}</dd></dl></details></li>`;
}
function markdown(entry) {
  const { rows } = lines(entry);
  const body = rows.map((r) => `- ${clockOf(entry, r.at)} ${r.said ? `**Você:** ${r.said}` : r.what}${r.how ? ` (${r.how}, ${r.ms || "sem tempo"}). ${r.saw}` : ""}`);
  return `# ${entry.request}\n\n${body.join("\n")}\n${entry.ending?.text ? `\n${entry.ending.text}\n` : ""}`;
}
