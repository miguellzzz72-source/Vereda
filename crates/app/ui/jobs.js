// Trabalhos longos: pedir, combinar, acompanhar e receber.
// `root` nasce aqui porque este arquivo já escuta cliques.
const root = $("companion");
let work = { jobs: [], now: null }, jobId = null, jobNote = "", diffText = null, branchName = null, sure = null;
const blank = () => ({ goal: "", project: localStorage.getItem("projeto") || "", installs: false, reviewer: "", max_usage: "80", max_minutes: "", busy: false });
let plan0 = blank();
const jobNow = () => work.jobs.find((j) => j.id === jobId);
const active = (j) => work.now?.id === j.id;
const doneOf = (j) => j.stages.filter((s) => s.progress === "done").length;
const REVIEWERS = { "": "Ele escolhe", codex: "Codex", open_code: "OpenCode", grok: "Grok", kiro: "Kiro", claude_code: "O próprio Claude Code" };

// Um trabalho que estava andando quando o app fechou aparece como parado.
function stateOf(j) {
  if (active(j)) return j.stages.length ? "working" : "planning";
  return ["working", "planning"].includes(j.status.kind) ? "paused" : j.status.kind;
}
const LABELS = { planning: "Estudando o projeto", ready: "Esperando seu ok", working: "", paused: "Parado", proven: "Pronto e provado", partial: "Terminou, falta conferir", stuck: "Precisa de você" };
const labelOf = (j) => { const s = stateOf(j); return s === "working" ? `Etapa ${Math.min(doneOf(j) + 1, j.stages.length)} de ${j.stages.length}` : LABELS[s]; };

function jobList() {
  const rows = work.jobs.map((j) => `<button type="button" class="job" data-job="${esc(j.id)}" ${view === "job" && j.id === jobId ? 'aria-current="true"' : ""}><span>${esc(j.goal)}</span><i class="lamp ${stateOf(j)}"></i><small>${labelOf(j)}</small></button>`).join("");
  return `<button type="button" class="new" data-view="new">Novo trabalho</button>${rows ? `<h3>Trabalhos</h3>${rows}` : ""}`;
}
const pickOne = (name, now, options) => `<select data-plan="${name}">${Object.entries(options).map(([v, l]) => `<option value="${v}" ${v === now ? "selected" : ""}>${l}</option>`).join("")}</select>`;
const stepRow = (cls, name, about = "", side = "") => `<li class="${cls}"><b>${esc(name)}</b><em>${side}</em>${about ? `<p>${about}</p>` : ""}</li>`;
const warnJob = () => jobNote ? `<p class="warn">${esc(jobNote)}</p>` : "";

function newJob() {
  const p = plan0, off = p.busy ? "disabled" : "";
  const claude = known?.find((a) => a.kind === "claude_code"), used = claude?.offer?.usage?.[0];
  const who = claude?.problem || (used ? `Tem ${100 - used.used_percent}% do limite ${span(used.window_minutes)} livre.` : "Com a sua conta, numa cópia do projeto.");
  return `${side()}<div class="view job-view">${hills(900, 260)}<div class="job-page"><h1>O que precisa ficar pronto?</h1><p>Diga só o resultado. Eu descubro o que falta saber, conduzo o agente e só digo que está pronto quando estiver provado.</p>${warnJob()}
    <textarea class="goal" id="goal" maxlength="8000" aria-label="Objetivo" placeholder="Colocar login com Google na loja, sem quebrar o login por e-mail" ${off}>${esc(p.goal)}</textarea>
    ${setRow("Pasta do projeto", p.project ? `<code>${esc(p.project)}</code>` : "Precisa usar git. Trabalho numa cópia: seus arquivos não mudam.", `<button class="quiet" type="button" data-folder ${off}>${p.project ? "Trocar" : "Escolher"}</button>`)}
    ${setRow("Quem faz", esc(who), '<span class="fixed">Claude Code</span>')}
    ${setRow("Quem revisa", "De preferência outra conta, para um erro não passar pelo mesmo olho.", pickOne("reviewer", p.reviewer, REVIEWERS))}
    ${setRow("Pode instalar sozinho", "Só dentro da cópia. Desligado, ele pergunta antes de baixar algo novo.", `<button class="switch" type="button" role="switch" aria-checked="${p.installs}" aria-label="Pode instalar sozinho" data-installs></button>`)}
    ${setRow("Parar quando chegar em", "O que vier primeiro. Dá para continuar depois.", `<div class="pair">${pickOne("max_usage", p.max_usage, { 50: "50% da conta", 70: "70% da conta", 80: "80% da conta", 95: "95% da conta" })}${pickOne("max_minutes", p.max_minutes, { "": "Sem horário", 60: "1 hora", 180: "3 horas", 480: "8 horas" })}</div>`)}
    <div class="go-row"><button class="primary" type="button" data-plan-it ${off}>${p.busy ? "Copiando o projeto…" : "Montar o plano"}</button><p>Nada começa antes do seu ok.</p></div></div>
    <aside class="map">${trail("novo", 0, false, "idle", 4)}<p>A trilha ganha uma parada por etapa.</p></aside></div>`;
}

// O que o plano traz: a visão do pronto, as etapas e o que ele escolheu sozinho.
const FOUND = { proven: ["ok", "Provado"], failed: ["fail", "Falhou"], unchecked: ["", "Não conferido"] };
const howOf = (c) => c.proof === "review" ? "Conferido por quem revisa." : `Prova: <code>${esc(c.proof.command)}</code>`;
const criteria = (j, checked) => `<ol class="steps">${j.criteria.map((c) => { const [cls, word] = checked ? FOUND[c.found] : ["", ""]; return stepRow(cls, c.what, checked && c.seen && c.proof === "review" ? esc(c.seen) : howOf(c), word); }).join("")}</ol>`;
const stages = (j) => `<ol class="steps">${j.stages.map((s) => stepRow({ done: "ok", doing: "now" }[s.progress] || "", s.title, s.progress === "done" ? (s.attempts > 1 ? `Precisou de ${s.attempts} tentativas.` : "") : s.progress === "doing" && s.attempts ? `Tentativa ${Math.min(s.attempts, 3)} de 3.` : s.proofs.map((p) => `<code>${esc(p)}</code>`).join(" "))).join("")}</ol>`;
const decided = (j) => j.decisions.length ? `<h2>O que decidi por você</h2><ol class="steps plain">${j.decisions.map((d) => stepRow("", d.what, esc(d.why))).join("")}</ol>` : "";
const forYou = (j) => j.left.length ? `<h2>Fica com você</h2><ol class="steps">${j.left.map((l) => stepRow("fail", l)).join("")}</ol>` : "";
const broken = (j) => { const bad = j.before.filter((c) => !c.passed); return bad.length ? `<p class="warn">Já falhava antes de eu começar: ${bad.map((c) => `<code>${esc(c.line)}</code>`).join(", ")}.</p>` : ""; };
const wishForm = (text, act) => `<form class="write wish" data-wish><input maxlength="8000" aria-label="Recado" placeholder="${text}"><button class="primary" type="submit">${act}</button></form>`;
const asButton = (what, text, cls = "quiet") => `<button type="button" class="${cls}" data-act="${what}">${text}</button>`;
const drop = () => sure === jobId ? `${asButton("discard", "Apagar mesmo", "danger")}<p>Apaga o trabalho e a cópia. Seu projeto fica como está.</p>` : asButton("sure", "Descartar");
const lasted = (since) => { const m = Math.floor((Date.now() / 1000 - since) / 60); return m < 1 ? "menos de um minuto" : m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min`; };

function jobPage() {
  const j = jobNow(); if (!j) return newJob();
  const s = stateOf(j), now = work.now, done = doneOf(j), all = j.stages.length;
  const head = `<h1>${esc(j.goal)}</h1>`, wishes = j.wishes?.length ? `<p class="wishes">Você pediu depois: ${j.wishes.map((w) => `“${esc(w)}”`).join(", ")}</p>` : "";
  const box = () => `<div class="live-box"><small>${s === "planning" ? "Estudando o projeto" : "Eu, para o Claude Code"}</small><p class="scroll" id="job-order">${esc(now.order || (s === "planning" ? "Vejo que provas ele já tem, o que já falha e o que precisa ser verdade no fim." : "Preparando a próxima ordem."))}</p><code id="job-doing">${esc(now.doing || "Começando")}</code></div>`;
  const body = {
    planning: () => `<p>Ainda não mudo nada. Trabalhando há ${lasted(now.started)}.</p>${warnJob()}${box()}<div class="go-row">${asButton("stop", "Parar")}</div>`,
    ready: () => `<p>Li o projeto e não mudei nada. Confira o caminho.</p>${warnJob()}${broken(j)}<h2>Para mim, está pronto quando</h2>${criteria(j)}<h2>Etapas</h2>${stages(j)}${decided(j)}${forYou(j)}
      ${wishForm("Quer mudar algo? Escreva e eu começo com isso", "Começar com isso")}<div class="go-row">${asButton("go", "Começar", "primary")}${drop()}</div>`,
    working: () => `<p>${labelOf(j)}. Trabalhando há ${lasted(now.started)}.</p>${warnJob()}${wishes}${box()}<h2>Etapas</h2>${stages(j)}${wishForm("Mude o rumo, sem parar o trabalho", "Mandar")}<div class="go-row">${asButton("pause", "Pausar no próximo ponto")}${asButton("stop", "Parar agora")}</div>`,
  }[s]?.() ?? after(j, s, wishes);
  const pose = { working: "acting", planning: "thinking", proven: "done", stuck: "trouble" }[s] || "idle";
  const at = s === "proven" ? 100 : all ? Math.max(4, (done / all) * 92) : 4;
  const account = known?.find((a) => a.kind === "claude_code")?.offer?.usage || [];
  const meters = account.map((u) => `<div class="meter ${u.used_percent >= 90 ? "high" : ""}"><span>Limite ${span(u.window_minutes)}</span><b>${u.used_percent}%</b><progress max="100" value="${u.used_percent}"></progress><small>${j.ways?.max_usage ? `Para em ${j.ways.max_usage}%` : ""}</small></div>`).join("");
  return `${side()}<div class="view job-view">${hills(900, 260)}<div class="job-page">${head}${body}</div>
    <aside class="map">${trail(`job${j.id}`, all, s === "proven", pose, at)}<p>${all ? `${done} de ${all} etapas provadas` : "Ainda sem etapas"}</p>${meters && s !== "ready" ? `<div class="account">${meters}</div>` : ""}</aside></div>`;
}
function after(j, s, wishes) {
  const about = { proven: "Pronto, e provado. Nada foi publicado, e seu projeto ainda não mudou.", partial: "Terminei, mas nem tudo foi provado.", paused: `Parei${j.status.why ? `: ${esc(j.status.why)}` : ", porque o app fechou"}. Continuo do último ponto bom.`, stuck: `Travei: ${esc(j.status.why || "não achei outro caminho")}` }[s];
  const ended = s === "proven" || s === "partial", some = doneOf(j) > 0;
  const act = branchName?.id === j.id ? `<p class="brought">Está no ramo <code>${esc(branchName.name)}</code> do seu projeto. Seus arquivos abertos não mudaram.</p>` : "";
  return `<p>${about}</p>${warnJob()}${wishes}${j.criteria.length ? `<h2>${ended ? "O que foi conferido" : "Para mim, está pronto quando"}</h2>${criteria(j, ended)}` : ""}${ended ? "" : j.stages.length ? `<h2>Etapas</h2>${stages(j)}` : ""}${decided(j)}${forYou(j)}${act}
    ${ended || s === "stuck" ? wishForm(s === "stuck" ? "Diga como seguir" : "Peça um ajuste", "Continuar com isso") : ""}
    <div class="go-row">${ended ? asButton("bring", "Trazer para o meu projeto", "primary") : asButton("go", "Continuar", "primary")}${some ? asButton("diff", diffText === null ? "Ver as mudanças" : "Esconder as mudanças") : ""}${drop()}</div>${diffText !== null ? diffView(diffText) : ""}`;
}
// As mudanças, por arquivo.
function diffView(text) {
  if (!text.trim()) return "<p>Nenhum arquivo mudou.</p>";
  return `<div class="diff">${text.split(/^diff --git /m).slice(1).map((part) => {
    const name = part.match(/ b\/(.*)/)?.[1] || "arquivo", body = part.split("\n").slice(1).filter((l) => !/^(index|---|\+\+\+|new file|deleted file|old mode|new mode|similarity)/.test(l));
    const count = (sign) => body.filter((l) => l[0] === sign).length;
    return `<details><summary><span>${esc(name)}</span><em>+${count("+")} −${count("-")}</em></summary><pre>${body.map((l) => `<span class="${{ "+": "plus", "-": "minus", "@": "at" }[l[0]] || ""}">${esc(l) || " "}</span>`).join("")}</pre></details>`;
  }).join("")}</div>`;
}

async function loadJobs() { work = await invoke("jobs"); }
async function showJob(id) { jobId = id; jobNote = ""; diffText = null; sure = null; await open("job"); }
async function attempt(run) {
  jobNote = "";
  try { await run(); } catch (error) { jobNote = String(error); }
  await loadJobs().catch(fail); paintView(true);
}
async function planIt() {
  const p = plan0;
  if (!p.goal.trim() || !p.project) { jobNote = p.goal.trim() ? "Escolha a pasta do projeto." : "Diga o que precisa ficar pronto."; return paintView(true); }
  p.busy = true; jobNote = ""; paintView(true);
  try {
    const id = await invoke("job_new", { goal: p.goal, project: p.project, installs: p.installs, ways: { reviewer: p.reviewer || null, max_usage: +p.max_usage, max_minutes: p.max_minutes ? +p.max_minutes : null } });
    localStorage.setItem("projeto", p.project); plan0 = blank(); await showJob(id);
  } catch (error) { p.busy = false; jobNote = String(error); paintView(true); }
}
const ACTS = {
  go: () => invoke("job_go", { id: jobId, wish: null }), pause: async () => { await invoke("job_pause"); jobNote = "Vou parar no próximo ponto, sem perder nada."; }, stop: () => invoke("job_stop", { id: jobId }),
  bring: async () => { branchName = { id: jobId, name: await invoke("job_bring", { id: jobId }) }; },
  diff: async () => { diffText = diffText === null ? await invoke("job_diff", { id: jobId }) : null; },
  sure: async () => { sure = jobId; }, discard: async () => { await invoke("job_discard", { id: jobId }); jobId = null; sure = null; view = "diary"; },
};
root.addEventListener("click", (e) => {
  const b = e.target.closest("button"); if (!b) return;
  if (b.dataset.job) showJob(b.dataset.job).catch(fail);
  else if (b.dataset.act) attempt(ACTS[b.dataset.act]);
  else if ("folder" in b.dataset) invoke("pick_folder").then((folder) => { if (folder) { plan0.project = folder; paintView(true); } }).catch(fail);
  else if ("installs" in b.dataset) { plan0.installs = !plan0.installs; paintView(true); }
  else if ("planIt" in b.dataset) planIt().catch(fail);
});
root.addEventListener("input", (e) => { if (e.target.id === "goal") plan0.goal = e.target.value; });
root.addEventListener("change", (e) => { if (e.target.dataset.plan) plan0[e.target.dataset.plan] = e.target.value; });
function sendWish(form) {
  const field = form.querySelector("input"), text = field.value.trim(); if (!text) return;
  field.value = "";
  attempt(async () => {
    if (active(jobNow())) { await invoke("job_wish", { text }); jobNote = "Anotado. Vale a partir da próxima ordem, e entra no que precisa ser provado."; }
    else await invoke("job_go", { id: jobId, wish: text });
  });
}
// Várias novidades por segundo viram uma atualização só. O pedido em andamento não é refeito.
let jobSoon = 0;
on("jobs", () => { if (!jobSoon) jobSoon = setTimeout(() => { jobSoon = 0; loadJobs().then(() => { if (view !== "new" && !root.querySelector("select:focus")) paintView(true); }).catch(fail); }, 400); });
