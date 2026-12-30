// Protótipo: dados de exemplo, nada é executado.
const TELAS = { pedir: "1. Pedir", combinar: "2. Combinar", acompanhar: "3. Acompanhar", chamar: "4. Quando ele te chama", resultado: "5. Resultado" };
const root = $("companion"); let tela = new URLSearchParams(location.search).get("tela") || "pedir";
const set = (name, about, control) => `<div class="set"><div><b>${name}</b><p>${about}</p></div>${control}</div>`;
const pick = (...all) => `<select>${all.map((x) => `<option>${x}</option>`).join("")}</select>`;
const seg = (now, ...all) => `<div class="seg">${all.map((x) => `<button type="button" aria-pressed="${x === now}">${x}</button>`).join("")}</div>`;
const button = (text, to, cls = "quiet") => `<button type="button" class="${cls}" ${to ? `data-tela="${to}"` : ""}>${text}</button>`;
const meter = (name, used, note) => `<div class="meter"><span>${name}</span><b>${used}%</b><progress max="100" value="${used}"></progress><small>${note}</small></div>`;

const STATUS = { pedir: null, combinar: ["dotask", "Esperando seu ok"], acompanhar: ["dotnow", "Etapa 3 de 5"], chamar: ["dotask", "Precisa de você"], resultado: ["dotnow", "Terminou às 03:12"] };
function side() {
  const s = STATUS[tela];
  return `<aside class="side"><button type="button" class="brand">${mascotTag("idle", 26)}<span>Vereda</span><i class="chevron"></i></button>
    <button type="button" class="new" data-tela="pedir">Novo trabalho</button>
    <div class="days">${s ? `<h3>Trabalhos</h3><button type="button" class="job" aria-current="true"><span>Login com Google na loja</span><i class="${s[0]}"></i><small>${s[1]}</small></button>` : ""}
    <h3>Pedidos rápidos</h3><button type="button"><span>responde a Ana que eu chego às 15h</span></button></div><button type="button">Ajustes</button>
    <div class="who"><b>Claude Code</b>Quem pensa por trás dos pedidos</div></aside>`;
}
const walk = (at, pose, note, extra = "") => { reached.set("job", at); return `<aside class="map">${trail("job", 5, false, pose).replace(/data-to="[^"]+"/, `data-to="${at}"`)}<p>${note}</p>${extra}</aside>`; };
const step = (cls, name, about, when = "") => `<li class="${cls}"><b>${name}</b><em>${when}</em><p>${about}</p></li>`;

const VIEWS = {
  pedir: () => `<div class="view job"><div class="job-page"><h1>O que precisa ficar pronto?</h1><p>Você descreve o resultado. Eu passo o trabalho ao agente, confiro e só paro quando estiver provado.</p>
    <textarea class="goal" aria-label="Objetivo">Colocar login com Google na loja, sem quebrar o login por e-mail que já existe.</textarea>
    ${set("Pasta do projeto", "O agente trabalha numa cópia separada. Seus arquivos só mudam se você aceitar no fim.", '<span class="field code">D:\\projetos\\loja</span>')}
    ${set("Como saber que ficou pronto", "Eu mesmo rodo isto. A palavra do agente não basta.", '<div class="pair"><span class="field code">npm test</span><button class="quiet" type="button">Outra prova</button></div>')}
    ${set("Quem faz", "Tem 61% do limite de 5 horas livre.", pick("Claude Code", "Codex", "OpenCode"))}
    ${set("Quem revisa", "Outro agente lê o trabalho sem saber quem fez. Assim um erro não passa pelo mesmo olho duas vezes.", pick("Codex", "OpenCode", "Ninguém"))}
    <h2>Até onde ele pode ir</h2>
    ${set("Autonomia", "Cria e muda arquivos na cópia e roda as provas. O resto ele pergunta.", seg("Na cópia", "Só planejar", "Na cópia", "Na cópia, com instalações"))}
    ${set("Parar quando chegar em", "O que vier primeiro. Ele para no fim de uma etapa e guarda tudo.", `<div class="pair">${pick("70% do limite de 5 h", "50%", "90%")}${pick("7 da manhã", "2 horas", "Sem horário")}</div>`)}
    <div class="go-row">${button("Montar o plano", "combinar", "primary")}<p>Nada começa antes do seu ok.</p></div></div>
    <aside class="map">${trail("novo", 0, false, "idle")}<p>A trilha ganha uma parada por etapa.</p></aside></div>`,
  combinar: () => `<div class="view job"><div class="job-page"><h1>Login com Google na loja</h1><p>Li o projeto sem mudar nada. Este é o caminho que proponho, e cada etapa tem a sua prova.</p><ol class="steps">
    ${step("", "Entender o login de hoje", "Prova: um resumo dos arquivos envolvidos, conferido pelo revisor.")}
    ${step("", "Preparar o banco para contas do Google", "Prova: a migração vai e volta sem perder dados de teste.")}
    ${step("", "Fazer o login com Google", "Prova: testes novos do caminho certo e dos erros.")}
    ${step("", "Colocar o botão nas telas", "Prova: eu abro a loja no navegador, clico e confiro o que aparece.")}
    ${step("", "Conferir tudo junto", "Prova: npm test inteiro, mais a revisão do Codex.")}</ol>
    <h2>Preciso saber antes</h2>${set("Quem já tem conta por e-mail e entra com o mesmo e-mail no Google", "Isso muda a etapa 2, então prefiro não adivinhar.", pick("Junta as duas contas", "Pergunta ao cliente", "Recusa"))}
    <div class="go-row">${button("Começar", "acompanhar", "primary")}${button("Mudar o plano")}<p>Para em 70% do limite ou às 7h.</p></div></div>${walk(4, "idle", "5 etapas, nenhuma feita")}</div>`,
  acompanhar: () => `<div class="view job"><div class="job-page"><h1>Login com Google na loja</h1><p>Etapa 3 de 5. Trabalhando há 1 hora e 24 minutos.</p>
    <div class="live"><small>Eu, para o Claude Code</small><p>Dois testes falharam: o login por e-mail parou de guardar a sessão. Conserte isso sem mexer nos testes antigos.</p><code>Claude Code está editando src/auth/session.ts</code></div>
    <h2>Etapas</h2><ol class="steps">${step("ok", "Entender o login de hoje", "Resumo conferido pelo Codex.", "8 min")}${step("ok", "Preparar o banco para contas do Google", "A migração foi e voltou. Precisou de 2 tentativas.", "31 min")}
    ${step("now", "Fazer o login com Google", "Tentativa 2 de 3. Testes: 46 passam, 2 falham.", "45 min")}${step("", "Colocar o botão nas telas", "")}${step("", "Conferir tudo junto", "")}</ol>
    <form class="write" style="margin:18px 0 0"><input aria-label="Recado" placeholder="Mude o rumo, sem parar o trabalho"><button class="primary" type="button">Mandar</button></form>
    <div class="go-row">${button("Pausar no fim da etapa")}${button("Parar agora")}</div></div>
    ${walk(52, "acting", "2 etapas provadas", `<div class="account">${meter("Uso do Claude Code", 58, "Para em 70%")}</div><div class="export"><button type="button">Ver o que mudou</button><button type="button">Ver a conversa</button></div>`)}</div>`,
  chamar: () => VIEWS.acompanhar(),
  resultado: () => `<div class="view job"><div class="job-page"><h1>O login com Google está pronto para você olhar</h1><p>Terminou às 03:12, depois de 3 horas e 6 minutos. Nada foi enviado nem publicado.</p>
    <table class="proof"><tr><td>npm test, rodado por mim na cópia</td><td>52 de 52 passaram</td></tr><tr><td>Entrar com Google, clicando na loja</td><td>Funcionou</td></tr><tr><td>Entrar por e-mail, como antes</td><td>Funcionou</td></tr><tr><td>Revisão do Codex</td><td>2 problemas, os 2 resolvidos</td></tr><tr><td>Login num celular de verdade</td><td class="no">Não testei</td></tr></table>
    <h2>O que decidi por você</h2><ol class="steps plain">${step("", "Guardei a sessão por 30 dias", "Era o que o login por e-mail já fazia.")}${step("", "Não instalei a biblioteca passport", "Você recusou à 01:40. Usei o que o projeto já tinha.")}</ol>
    <h2>Falta você fazer</h2><ol class="steps">${step("fail", "Criar a chave do Google para o site no ar", "Precisa da sua conta. O passo a passo está em LEIA-ME.md.")}</ol>
    <div class="go-row">${button("Ver as mudanças", "", "primary")}${button("Trazer para o meu projeto")}${button("Pedir um ajuste", "acompanhar")}${button("Descartar")}</div></div>
    ${walk(100, "done", "5 etapas provadas", `<div class="account">${meter("Uso do Claude Code", 67, "Parou antes dos 70%")}${meter("Uso do Codex", 12, "Só revisões")}</div>`)}</div>`,
};
function show(next) {
  tela = TELAS[next] ? next : "pedir"; document.body.dataset.tela = tela;
  $("passos").innerHTML = `<b>Protótipo</b>${Object.entries(TELAS).map(([id, n]) => `<button type="button" data-tela="${id}" ${id === tela ? "aria-current" : ""}>${n}</button>`).join("")}`;
  root.innerHTML = side() + VIEWS[tela]();
  $("ilha").innerHTML = `<header>${mascotTag("waiting", 25)}Vereda</header><h2>O Claude Code quer instalar uma biblioteca. Pode?</h2><div class="paper">passport-google, no projeto loja<small>npm install passport-google-oauth20</small></div><p>Isso baixa código da internet. Sem resposta, ele segue nas etapas que não dependem disso.</p><div class="acts"><button class="yes" data-tela="acompanhar">Pode, só esta vez</button><button data-tela="acompanhar">Não, use o que já tem</button></div>`;
  walkTrail(); paint();
}
addEventListener("click", (e) => { const to = e.target.closest("[data-tela]:not(body)")?.dataset.tela; if (to) show(to); });
addEventListener("submit", (e) => e.preventDefault());
show(tela);
