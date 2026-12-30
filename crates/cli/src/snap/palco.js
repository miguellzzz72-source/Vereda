// O outro lado da interface, de mentira, para fotografar cada estado sem abrir o app.
(() => {
  // Quem fotografa procura esta marca: uma página quebrada não pode virar foto.
  const broken = (what) => console.log(`PALCO-DEFEITO ${what} FIM`);
  addEventListener("error", (e) => broken(e.message));
  addEventListener("unhandledrejection", (e) => broken(e.reason));
  const complain = console.error;
  console.error = (...what) => { broken(what.join(" ")); complain(...what); };
  const question = new URLSearchParams(location.search), scene = question.get("cena"), theme = question.get("luz") || "light";
  const listeners = {}, START = 1767100000;
  const config = {
    schema_version: 1, languages: ["pt-BR"], hotkeys: { talk: "alt+q", stop: "escape" }, provider: { kind: "claude_code", model: null, effort: "high", base_url: null, api_key_ref: null },
    privacy: { send_screenshots: false, send_ui_tree: true, block_password_managers: true, excluded_apps: [] }, limits: {},
    interface: { theme, face: question.get("tema") || "vereda", motion: question.get("movimento") || "system", hide_hud: false, close_to_tray: true }, latency: "balanced",
    speech: { enabled: true, microphone: null, model_dir: null }, updates: { automatic: true }, guests: { attend: true },
    modes: { current: question.get("modo") || "general", project: null, sales: { offer: "Vasos de barro feitos à mão, em 3 tamanhos", prices: "Pequeno R$ 60, médio R$ 90, grande R$ 140", discount: "10% a partir de 3 peças. Mais que isso, só comigo", delivery: "Grátis em Curitiba. Resto do Brasil, calcular antes de prometer", tone: "Próximo e direto, sem insistir", never: "Prazo menor que 3 dias" } },
  };
  let clock = 0;
  const trace = (event, wait = 0) => ({ kind: "trace", record: { at_ms: (clock += wait), event } });
  const gesture = (tool, label, evidence, took) => [
    trace({ type: "action_proposed", tool }, 900), { kind: "gesture", label },
    trace({ type: "action_finished", delivery: "delivered", evidence }, took),
  ];
  const changed = { kind: "tree_changed" }, right = { kind: "value_observed", matches_expected: true };
  const diary = [
    { id: 1, request: "abre a planilha de gastos e soma o mês", started: START - 5400, notes: gesture("open_path", "Abrindo gastos.xlsx", changed, 640), ending: { kind: "completed", text: "Dezembro fechou em R$ 2.318,40." } },
    { id: 2, request: "responde a Ana que eu chego às 15h", started: START, notes: [
      ...gesture("control_window", "Trazendo a conversa", { kind: "window_focused" }, 210), ...gesture("click", "Clicando em Mensagem", changed, 90),
      ...gesture("type_text", "Digitando a resposta", right, 480), { kind: "correction", text: "na verdade às 15h30" },
      ...gesture("type_text", "Corrigindo o horário", right, 390), trace({ type: "consent_answered", granted: true }, 2100), ...gesture("click", "Clicando em Enviar", changed, 110),
    ], ending: { kind: "completed", text: "Enviei para a Ana: “Chego às 15h30.”" } },
  ];
  const efforts = ["low", "medium", "high", "xhigh", "max"], soon = (hours) => new Date(Date.now() + hours * 36e5).toISOString();
  const claude = { plan: "pro", default_model: "Opus 5.6", models: [["opus", "Opus 5.6"], ["sonnet", "Sonnet 5.6"], ["haiku", "Haiku 5.5"]].map(([id, name]) => ({ id, name, efforts })), usage: [{ window_minutes: 300, used_percent: 39, resets_at: soon(2) }, { window_minutes: 10080, used_percent: 92, resets_at: soon(80) }] };
  const codex = { plan: "plus", usage: [{ window_minutes: 300, used_percent: 97, resets_at: 1767110000 }] };
  const command = (line) => ({ command: line });
  const stage = (title, progress, attempts = 0, proofs = ["npm test"]) => ({ title, order: "", proofs, progress, attempts });
  const job = { id: "1", goal: "Colocar login com Google na loja, sem quebrar o login por e-mail", project: "D:\\projetos\\loja", autonomy: "copy", ways: { reviewer: null, max_usage: 80, max_minutes: null }, wishes: [], status: { kind: "working" }, replans: 0,
    criteria: [["Quem usa Google entra em um clique", command("npm test -- google")], ["O login por e-mail funciona como antes", command("npm test")], ["Os erros aparecem em português claro", "review"]].map(([what, proof]) => ({ what, proof, found: "unchecked", seen: "" })),
    stages: [stage("Entender o login de hoje", "done", 1), stage("Preparar o banco para contas do Google", "done", 2), stage("Fazer o login com Google", "doing", 2), stage("Colocar o botão nas telas", "todo"), stage("Conferir tudo junto", "todo")],
    before: [{ line: "npm run lint", passed: false, tail: "" }], decisions: [{ what: "Quem já tem conta com o mesmo e-mail entra na mesma conta", why: "é o que a pessoa espera, e dá para desfazer" }], left: ["Criar a chave do Google para o site no ar"] };
  let now = { id: "1", started: Date.now() / 1000 - 5040, order: "Dois testes falharam: o login por e-mail parou de guardar a sessão. Conserte isso sem mexer nos testes antigos.", doing: "Editando src/auth/session.ts" };
  const replies = {
    jobs: () => ({ jobs: [job], now }),
    job_diff: () => "diff --git a/src/auth/google.ts b/src/auth/google.ts\nnew file mode 100644\n--- /dev/null\n+++ b/src/auth/google.ts\n@@ -0,0 +1,2 @@\n+export const entrar = () => {\n+};\n",
    pick_folder: () => "D:\\projetos\\loja",
    overview: () => ({ config: structuredClone(config), config_error: null, shortcut_problem: null, diary, running: false }),
    providers: () => [["claude_code", null, claude], ["codex", null, codex], ["open_code", null, {}], ["kiro", null, {}], ["grok", "Falta entrar na conta: rode `grok login` no terminal."]].map(([kind, problem, offer]) => ({ kind, problem, offer: { plan: null, default_model: null, models: [], usage: [], ...offer } })),
    links: () => ({ recipe: "{}", problem: null, programs: [["claude_code", "Claude Code", "on"], ["claude_desktop", "Claude, o app de conversa", "off"], ["codex", "Codex", "off"], ["open_code", "OpenCode", "elsewhere"], ["grok", "Grok", "not_installed"]].map(([program, name, state]) => ({ program, name, state, problem: null })) }),
    voice_state: () => ({ installed: true, installing: false, download: 488353808, microphones: ["Microfone USB"] }),
    save_config: ({ config: next }) => { Object.assign(config, next); fire("look", next.interface); fire("mode", next.modes.current); },
    update_state: () => ({ current: "0.1.0", status: { kind: "current" } }),
  };
  window.__TAURI__ = {
    core: { invoke: async (name, args) => replies[name]?.(args) },
    event: { listen: async (name, run) => { listeners[name] = run; } },
  };
  const fire = (name, payload) => listeners[name]?.({ payload });
  const working = (guest = null) => { fire("began", { request: "responde a Ana", guest }); fire("trace", { event: { type: "action_finished", delivery: "delivered" } }); fire("trace", { event: { type: "action_finished", delivery: "delivered" } }); };
  const scenes = {
    escrever: () => fire("call", false),
    ouvindo: () => { fire("call", true); fire("voice", { kind: "partial", text: "responde a Ana que eu chego às" }); fire("voice", { kind: "level", value: 0.7 }); },
    agindo: () => { working(); fire("gesture", { label: "Digitando a resposta" }); },
    pergunta: () => { working(); fire("question", { action: "clicar em \"Enviar\"", app: "Mensagens", window: "Ana", details: "{\"on\":\"e14\"}", reasons: ["pode enviar algo a outra pessoa"] }); },
    chave: () => { document.querySelector("[data-own]").click(); document.getElementById("own").scrollIntoView({ block: "center" }); },
    visita: () => { working("Claude Code"); },
    conta: () => document.querySelector(".account").previousElementSibling.previousElementSibling.previousElementSibling.scrollIntoView(),
    quem: () => document.querySelector("[data-recipe]").closest(".set").scrollIntoView({ block: "end" }),
    pensando: () => working(),
    dizendo: () => { working(); fire("trace", { event: { type: "said", text: "Vamos por partes." } }); },
    venda: () => { working(); fire("trace", { event: { type: "said", text: "Da sua ficha: 10% a partir de 3 peças, entrega grátis em Curitiba." } }); fire("question", { guest: null, action: "clicar em \"Enviar\"", app: "WhatsApp", window: "Ana", details: "{}", reasons: [] }); },
    plano: () => { now = null; job.status = { kind: "ready" }; job.stages.forEach((s) => { s.progress = "todo"; s.attempts = 0; }); fire("jobs"); },
    feito: () => { now = null; job.status = { kind: "proven" }; job.stages.forEach((s) => { s.progress = "done"; }); job.criteria.forEach((c) => { c.found = "proven"; if (c.proof === "review") c.seen = "As três mensagens novas estão em src/auth/erros.ts."; }); fire("jobs"); },
    menu: () => document.querySelector("[data-menu]").click(),
    temas: () => document.querySelector(".settings .wardrobe").scrollIntoView({ block: "center" }),
    vazio: () => { diary.length = 0; fire("view", "diary"); },
    pronto: () => { working(); fire("ended", { kind: "completed", text: "Enviei para a Ana: “Chego às 15h30.”" }); },
  };
  addEventListener("load", () => setTimeout(() => scenes[scene]?.(), 300));
  // Na vida real a ilha flutua sobre o que estiver aberto.
  if (location.pathname.endsWith("island.html")) addEventListener("DOMContentLoaded", () => { document.documentElement.style.background = theme === "dark" ? "#2b3331" : "#a9b8b1"; });
})();
