// O que as três janelas usam.
// Os temas: cada um troca nome, mascote e cores. `kind` é a conta que combina com ele.
const FACES = {
  vereda: { name: "Vereda" }, claude: { name: "Claude", kind: "claude_code" },
  codex: { name: "Codex", kind: "codex" }, open_code: { name: "OpenCode", kind: "open_code" },
};
const $ = (id) => document.getElementById(id);
const { invoke } = window.__TAURI__.core;
const on = (name, run) => window.__TAURI__.event.listen(name, (e) => run(e.payload));
// Todo texto que vem da tela, do modelo ou do usuário passa por aqui antes de virar HTML.
const esc = (text) => String(text ?? "").replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const fail = (error) => console.error(error);

// O tema e o movimento vêm no endereço da janela, para ela já nascer pronta, e depois por evento.
let face = "vereda", NAME = FACES[face].name, still = false;
const calmSystem = matchMedia("(prefers-reduced-motion: reduce)");
function dress({ face: next, motion }) {
  face = FACES[next] ? next : "vereda"; NAME = FACES[face].name;
  still = motion === "reduced" || (motion !== "full" && calmSystem.matches);
  Object.assign(document.documentElement.dataset, { face, motion: still ? "reduced" : "full" });
  dispatchEvent(new Event("dressed"));
}
const asked = new URLSearchParams(location.search);
dress({ face: asked.get("tema"), motion: asked.get("movimento") });
on("look", dress);

const TOOLS = {
  click: "Clicou", type_text: "Digitou", set_toggle: "Marcou uma opção", select_option: "Escolheu uma opção", press_keys: "Usou um atalho",
  hold_key: "Segurou uma tecla", scroll: "Rolou a página", drag: "Arrastou", draw: "Desenhou", read_clipboard: "Leu o que foi copiado",
  write_clipboard: "Copiou um texto", copy_files: "Copiou arquivos", launch_app: "Abriu um programa", open_url: "Abriu um site",
  open_path: "Abriu um arquivo", list_files: "Procurou arquivos", list_windows: "Viu as janelas abertas", list_tabs: "Viu as abas abertas",
  focus_tab: "Trocou de aba", control_window: "Mexeu numa janela", capture_screen: "Olhou a tela", capture_region: "Olhou um pedaço da tela",
  chess: "Jogou xadrez", wait: "Esperou", inspect: "Leu a janela", finish: "Concluiu",
};
const ENDINGS = {
  cancelled: "Parei.", left: "A visita acabou.", stalled: "Não consegui avançar.", step_limit: "Cheguei ao limite de passos.", failed: "Algo deu errado.",
  timeout: "O modelo não respondeu a tempo.", disconnected: "Perdi a conexão.", auth: "Seu login expirou.", quota: "Sua cota acabou por agora.",
  unknown: "O modelo não respondeu.",
};
