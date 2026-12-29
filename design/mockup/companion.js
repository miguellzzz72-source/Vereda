// Janela principal: caderno, ajustes e boas-vindas. Dados de exemplo.
const PLAN = ["Abrir uma nova mensagem", "Escrever para a Ana", "Conferir o texto", "Enviar, com seu aval"];
const CLAY = ["#9a5334", "#b5673f", "#c97a51", "#b96b43"];
const nest = (level, pose = "idle") => `<canvas class="px oven" data-pose="${pose}" data-nest="${level}" role="img" aria-label="Ninho com ${level} de 4 camadas"></canvas>`;

const LOG = [
  { t: "09:41:02", said: "Avisa a Ana que a reunião passou para quinta às 15h." },
  { t: "09:41:03", what: "Olhou a janela do Correio", ms: "0,1 s", how: "inspect", saw: "38 elementos lidos. Nenhuma captura de tela." },
  { t: "09:41:04", what: "Abriu uma nova mensagem", ms: "0,2 s", how: 'click {"on":"e4"}', saw: "O campo Para apareceu." },
  { t: "09:41:05", what: "Escreveu o destinatário, o assunto e o texto", ms: "1,3 s", how: 'type_text {"into":"e19", …}', saw: "Os três campos ficaram como pedido." },
  { t: "09:41:07", said: "Na verdade, sexta.", fix: true },
  { t: "09:41:08", what: "Trocou quinta por sexta", ms: "0,4 s", how: 'type_text {"into":"e21", …}', saw: "O texto agora diz sexta às 15h." },
  { t: "09:41:09", what: "Pediu seu aval antes de enviar", ms: "3,1 s", how: 'click {"on":"e23"}', saw: "Você respondeu “pode enviar”." },
  { t: "09:41:12", what: "Enviou e confirmou", ms: "0,6 s", how: 'click {"on":"e23"}', saw: "“Mensagem enviada” apareceu na janela." },
];

const entry = (e) => `<li><time>${e.t}</time>${e.said
  ? `<p class="said${e.fix ? " fix" : ""}">“${e.said}”</p>`
  : `<details><summary><span>${e.what}</span><em>${e.ms}</em></summary><dl><dt>Gesto</dt><dd class="code">${e.how}</dd><dt>O que viu</dt><dd>${e.saw}</dd><button class="copy" type="button">Copiar passo</button></dl></details>`}</li>`;

const side = (view) => `<aside class="side">
  <div class="brand">${birdTag("idle", 2)}${NAME}</div>
  <button type="button" data-view="diary" ${view === "diary" ? "aria-current" : ""}>Avisar a Ana sobre a reunião</button>
  <h3>Mais cedo</h3>
  <button type="button">Juntar os recibos de novembro</button><button type="button">Achar o orçamento da oficina</button>
  <h3>Ontem</h3>
  <button type="button">Desenhar a planta da varanda</button><button type="button">Partida contra o bot do Chess.com</button>
  <div class="grow"></div>
  <button type="button" data-view="settings" ${view === "settings" ? "aria-current" : ""}>Ajustes</button>
  <div class="who"><b>Claude Code</b>Conectado com a sua assinatura</div></aside>`;

const row = (name, text, control) => `<div class="set"><div><b>${name}</b><p>${text}</p></div>${control}</div>`;
const toggle = (name, on) => `<button class="switch" type="button" role="switch" aria-checked="${on}" aria-label="${name}"></button>`;
const choice = (options, on) => `<div class="seg">${options.map((o) => `<button type="button" aria-pressed="${o === on}">${o}</button>`).join("")}</div>`;

const VIEWS = {
  diary: () => side("diary") + `<div class="view diary">
    <article class="page"><h1>Avisar a Ana que a reunião mudou para sexta</h1>
      <p class="sum">Hoje às 09:41. Levou 10 segundos, com uma correção sua no meio.</p>
      <ol class="log">${LOG.map(entry).join("")}</ol></article>
    <aside class="nest">${nest(4, "done")}<ol>${PLAN.map((p, i) => `<li style="--c:${CLAY[i]}">${p}</li>`).reverse().join("")}</ol>
      <div class="export"><button type="button">Exportar Markdown</button><button type="button">Exportar JSON</button></div></aside>
    <form class="write"><input aria-label="Pedido" placeholder="Peça alguma coisa, ou aperte Ctrl Alt Espaço e fale"><button class="primary" type="submit">Pedir</button></form></div>`,
  settings: () => side("settings") + `<div class="view settings"><h1>Ajustes</h1>
    <h2 style="margin-top:0">O que sai do seu computador</h2><p>Só o necessário para o modelo entender o pedido, e só durante uma tarefa.</p>
    ${row("O texto do que você disse", "É o próprio pedido.", '<span class="fixed">Sempre sai</span>')}
    ${row("Os nomes dos botões e campos na tela", `Sem isto, o ${NAME} não sabe onde agir.`, toggle("Nomes da tela", true))}
    ${row("Capturas da tela", "Ajudam em desenho, jogos e páginas sem texto.", toggle("Capturas da tela", false))}
    ${row("O áudio da sua voz", "A transcrição acontece neste computador.", '<span class="fixed">Nunca sai</span>')}
    ${row("Senhas e gerenciadores de senha", `O ${NAME} não lê, não fotografa e não digita neles.`, '<span class="fixed">Nunca saem</span>')}
    <h2>Quem pensa</h2><p>Use a assinatura que você já tem ou uma chave de API.</p>
    ${row("Claude Code", "Conectado.", '<button class="quiet" type="button">Trocar de conta</button>')}
    ${row("OpenCode", "Instalado, pronto para usar.", '<button class="quiet" type="button">Usar este</button>')}
    <h2>Jeito de agir</h2><p>Mais calma ajuda em computadores e apps lentos.</p>
    ${row("Ritmo", "Quanto esperar a tela assentar entre um gesto e outro.", choice(["Instantâneo", "Equilibrado", "Cuidadoso"], "Equilibrado"))}
    ${row("Falar", "Aperte uma vez para abrir o microfone e outra para fechar.", "<span><kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>Espaço</kbd></span>")}
    ${row("Parar tudo", "Solta o mouse e o teclado na hora.", "<kbd>Esc</kbd>")}
    <h2>Na tela</h2><p>O que aparece enquanto você trabalha.</p>
    ${row("Tema", "Papel de dia, carvão à noite.", choice(["Do sistema", "Claro", "Escuro"], "Do sistema"))}
    ${row("Esconder o notch", "Os atalhos continuam valendo, e as respostas vão para o caderno.", toggle("Esconder o notch", false))}
    ${row("Respostas escritas na tela", "Aparecem num canto livre em vez do notch.", toggle("Respostas na tela", false))}
    ${row("Continuar aberto ao fechar a janela", `O ${NAME} fica na bandeja do sistema.`, toggle("Continuar na bandeja", false))}</div>`,
  welcome: () => `<div class="view hello"><div class="hello-text">
    <h1>Peça falando. Mude de ideia no meio.</h1>
    <p>O ${NAME} usa o mouse e o teclado por você, mostra cada gesto e pergunta antes de enviar, pagar ou apagar.</p>
    <ol><li><span>Entrar com a assinatura que você já usa</span><em>Claude Code conectado</em></li>
      <li><span>Baixar a voz, que roda neste computador</span><button class="quiet" type="button">Baixar</button></li>
      <li><span>Permitir o microfone</span><button class="quiet" type="button">Permitir</button></li></ol>
    <button class="primary" type="button" data-view="diary">Fazer o primeiro pedido</button></div>
    <div class="hello-art">${nest(3)}</div></div>`,
};
