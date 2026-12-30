// O outro lado da interface, de mentira, para fotografar cada estado sem abrir o app.
(() => {
  // Quem fotografa procura esta marca: uma página quebrada não pode virar foto.
  const broken = (what) => console.log(`PALCO-DEFEITO ${what} FIM`);
  addEventListener("error", (e) => broken(e.message));
  addEventListener("unhandledrejection", (e) => broken(e.reason));
  const complain = console.error;
  console.error = (...what) => { broken(what.join(" ")); complain(...what); };
  const question = new URLSearchParams(location.search), scene = question.get("cena"), theme = question.get("tema") || "light";
  const listeners = {}, START = 1767100000;
  const config = {
    schema_version: 1, languages: ["pt-BR"], hotkeys: { talk: "alt+q", stop: "escape" }, provider: { kind: "claude_code" },
    privacy: { send_screenshots: false, send_ui_tree: true, block_password_managers: true, excluded_apps: [] }, limits: {},
    interface: { theme, hide_hud: false, close_to_tray: true }, latency: "balanced",
    speech: { enabled: true, microphone: null, model_dir: null }, updates: { automatic: true },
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
  const replies = {
    overview: () => ({ config: structuredClone(config), config_error: null, shortcut_problem: null, diary, running: false }),
    providers: () => [["claude_code", null], ["codex", null], ["open_code", "a CLI não está instalada"], ["kiro", null]].map(([kind, problem]) => ({ kind, problem })),
    voice_state: () => ({ installed: true, installing: false, download: 488353808, microphones: ["Microfone USB"] }),
    update_state: () => ({ current: "0.1.0", status: { kind: "current" } }),
  };
  window.__TAURI__ = {
    core: { invoke: async (name, args) => replies[name]?.(args) },
    event: { listen: async (name, run) => { listeners[name] = run; } },
  };
  const fire = (name, payload) => listeners[name]?.({ payload });
  const working = () => { fire("began", "responde a Ana"); fire("trace", { event: { type: "action_finished", delivery: "delivered" } }); fire("trace", { event: { type: "action_finished", delivery: "delivered" } }); };
  const scenes = {
    escrever: () => fire("call", false),
    ouvindo: () => { fire("call", true); fire("voice", { kind: "partial", text: "responde a Ana que eu chego às" }); fire("voice", { kind: "level", value: 0.7 }); },
    agindo: () => { working(); fire("gesture", { label: "Digitando a resposta" }); },
    pergunta: () => { working(); fire("question", { action: "clicar em \"Enviar\"", app: "Mensagens", window: "Ana", details: "{\"on\":\"e14\"}", reasons: ["pode enviar algo a outra pessoa"] }); },
    chave: () => { document.querySelector("[data-own]").click(); document.getElementById("own").scrollIntoView({ block: "center" }); },
    pronto: () => { working(); fire("ended", { kind: "completed", text: "Enviei para a Ana: “Chego às 15h30.”" }); },
  };
  addEventListener("load", () => setTimeout(() => scenes[scene]?.(), 300));
  // Na vida real a ilha flutua sobre o que estiver aberto.
  if (location.pathname.endsWith("island.html")) addEventListener("DOMContentLoaded", () => { document.documentElement.style.background = theme === "dark" ? "#2b3331" : "#a9b8b1"; });
})();
