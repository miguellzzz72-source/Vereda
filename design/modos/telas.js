// Protótipo: dados de exemplo, nada é executado.
const TELAS = { trocar: "1. Trocar de modo", conversa: "2. Conversa", venda: "3. Venda", ficha: "4. A ficha da venda", programar: "5. Programação", criar: "6. Criar o seu" };
let tela = new URLSearchParams(location.search).get("tela") || "trocar";
// Cada modo dá um acessório ao tamanduá: óculos para programar, gravata para vender, balão para conversar.
const WEAR = {
  geral: () => {},
  conversa: (c) => { fill(c, "#fbf0e0", 29, 1, 7, 5); fill(c, "#fbf0e0", 30, 6, 2); for (const x of [30, 32, 34]) fill(c, "#5a3324", x, 3); },
  venda: (c) => { fill(c, "#c0392b", 17, 18, 2, 1); fill(c, "#c0392b", 16, 19, 4, 2); fill(c, "#e05a45", 17, 19, 1); fill(c, "#c0392b", 17, 21, 2, 3); },
  programar: (c) => { fill(c, "#17120e", 17, 10, 8); fill(c, "#17120e", 20, 10, 1, 4); fill(c, "#17120e", 24, 10, 1, 4); fill(c, "#17120e", 20, 13, 5); fill(c, "#9fd8ef", 21, 11, 3, 2); fill(c, "#17120e", 22, 11, 1, 2); },
};
for (const [id, wear] of Object.entries(WEAR)) CAST[id] = { ...CAST.vereda, draw: (c, look) => { drawAnteater(c, look); wear(c); }, big: undefined };
const MODES = {
  geral: ["Geral", "Faz qualquer pedido no computador"], conversa: ["Conversa", "Só fala e explica, não mexe em nada"],
  venda: ["Venda", "Responde clientes com o que está na sua ficha"], programar: ["Programação", "Entende o projeto e conduz trabalhos longos"],
};
const face4 = (id, size = 25) => mascotTag("still", size, id);
const pill = (mode, text) => `<div class="isle pill">${face4(mode)}<button class="chip" data-tela="trocar">${MODES[mode][0]}</button><span class="field">${text}</span><i class="send"></i></div>`;
const head = (mode, name = "Vereda") => `<header>${face4(mode)}<span>${name}</span><button class="chip" data-tela="trocar">${MODES[mode][0]}</button></header>`;
const side = (mode) => `<aside class="side"><button type="button" class="brand">${face4(mode, 26)}<span>Vereda</span><i class="chevron"></i></button>
  <div class="modes" role="group" aria-label="Modo">${Object.entries(MODES).map(([id, [name]]) => `<button type="button" data-tela="${{ geral: "trocar", conversa: "conversa", venda: "ficha", programar: "programar" }[id]}" aria-pressed="${id === mode}">${name}</button>`).join("")}</div>
  <button type="button" class="new">${{ venda: "Atender agora", programar: "Novo trabalho", conversa: "Nova conversa" }[mode] || "Novo trabalho"}</button><div class="days"><h3>${{ venda: "Esperando resposta", programar: "Trabalhos", conversa: "Conversas" }[mode] || "Pedidos rápidos"}</h3>${({ venda: ["Ana, há 12 min", "Rui, desde ontem"], programar: ["Login com Google na loja"], conversa: ["Como funciona o Pix parcelado"] }[mode] || ["responde a Ana que eu chego às 15h"]).map((x, i) => `<button type="button" ${i ? "" : 'aria-current="true"'}><span>${x}</span></button>`).join("")}</div><button type="button">Ajustes</button><div class="who"><b>Claude Code</b>Quem pensa por trás dos pedidos</div></aside>`;
const set = (name, about, control) => `<div class="set"><div><b>${name}</b><p>${about}</p></div>${control}</div>`;
const ligado = '<button class="switch" type="button" role="switch" aria-checked="true"></button>', desligado = '<button class="switch" type="button" role="switch" aria-checked="false"></button>';

const VIEWS = {
  trocar: () => `<div class="desk">${pill("geral", "O que você quer que eu faça?")}<div class="pick">${Object.entries(MODES).map(([id, [name, about]], i) => `<button type="button" data-tela="${{ geral: "trocar", conversa: "conversa", venda: "venda", programar: "programar" }[id]}" aria-pressed="${!i}">${face4(id)}<b>${name}</b><small>${about}</small><kbd>${i + 1}</kbd></button>`).join("")}</div>
    <p class="hint">No notch, o modo fica ao lado do mascote. Tab passa para o próximo, e falar “modo venda” também troca. O mascote muda de acessório, para você saber em que modo está sem ler.</p></div>`,
  conversa: () => `<div class="comp">${side("conversa")}<div class="view job-view full">${hills(900, 260)}<div class="job-page"><div class="talk"><p class="you">“o que muda se eu parcelar no Pix em vez do cartão?”</p><p class="it">No cartão, a loja recebe e o banco cobra você depois. No Pix parcelado, quem empresta é o banco na hora: a loja recebe tudo, e os juros aparecem no seu contrato, não no preço.</p><p class="it">Compare sempre o total das parcelas. Quer que eu olhe a oferta que está aberta na sua tela?</p></div><div class="go-row"><button class="quiet">Olhar só esta janela</button><button class="quiet" data-tela="trocar">Fazer isso por mim, no modo Geral</button></div><form class="write wish"><input placeholder="Continue a conversa"><button class="primary" type="button">Enviar</button></form></div>
    <aside class="map"><div class="who-am">${face4("conversa", 125)}</div><p>Aqui ele não clica, não digita e não abre nada. Só vê a tela quando você manda.</p></aside></div></div>`,
  venda: () => `<div class="desk"><div class="isle card">${head("venda")}<p>A Ana quer desconto em 3 vasos.</p><div class="draft">Oi, Ana! Levando os 3, faço 10% de desconto: sai de R$ 270 por R$ 243, e a entrega em Curitiba é grátis. Chega até sexta. Quer que eu separe na cor areia?</div><p class="note">Da sua ficha: 10% a partir de 3 peças, entrega grátis em Curitiba. O prazo vem da mensagem de ontem.</p><div class="acts"><button class="yes">Enviar</button><button>Escrever de outro jeito</button><button>Deixar na caixa</button></div></div>
    <div class="chat"><h3>Ana, no WhatsApp</h3><div><p>Oi! Vi os vasos de barro no Instagram, ainda tem?</p><p class="me">Temos sim, Ana! R$ 90 cada um.</p><p>Se eu levar 3 você faz um precinho? Sou de Curitiba</p><p class="box">Oi, Ana! Levando os 3, faço 10% de desconto…</p></div></div><p class="hint">Ele lê a conversa aberta, escreve na caixa e espera. Quem envia é sempre você.</p></div>`,
  ficha: () => `<div class="comp">${side("venda")}<div class="view job-view full">${hills(900, 260)}<div class="job-page"><h1>O que eu posso dizer aos clientes</h1><p>Só respondo com o que está aqui. O que faltar, eu pergunto a você e guardo a resposta.</p>
    <table class="facts"><tr><td>O que você vende</td><td>Vasos de barro feitos à mão, em 3 tamanhos</td></tr><tr><td>Preços</td><td>Pequeno R$ 60, médio R$ 90, grande R$ 140</td></tr><tr><td>Desconto</td><td>10% a partir de 3 peças. Mais que isso, só com você</td></tr><tr><td>Entrega</td><td>Grátis em Curitiba. Resto do Brasil, calcular antes de prometer</td></tr><tr><td>Jeito de falar</td><td>Próximo e direto, sem insistir</td></tr><tr><td>Nunca prometer</td><td>Prazo menor que 3 dias, cor que não está pronta</td></tr></table>
    <div class="go-row"><button class="primary">Montar a partir do meu site</button><button class="quiet">Editar</button></div>
    <h2>Limites</h2>${set("Avisar quando chegar mensagem", "Olha só a conversa que estiver aberta.", desligado)}${set("Lembrar quem ficou sem resposta", "Aparece no notch, no fim do dia.", ligado)}</div>
    <aside class="map"><div class="who-am">${face4("venda", 125)}</div><p>A ficha fica só neste computador. Vai ao modelo durante o atendimento.</p></aside></div></div>`,
  programar: () => `<div class="desk"><div class="isle card">${head("programar")}<p>Isto é maior que um ajuste. Levo como trabalho?</p><p class="note">“coloca login com Google na loja” mexe em 4 partes do projeto. Eu faço numa cópia, provo e te chamo no fim. Uso a loja, que está aberta no seu editor.</p><div class="acts"><button class="yes">Levar como trabalho</button><button>Só me explicar</button></div></div>
    <div class="chat"><h3>O que muda neste modo</h3><div><p><b>Pergunta curta:</b> “por que esse teste falha?” Ele lê o projeto e responde no notch, sem mudar nada.</p><p><b>Ajuste pequeno:</b> faz na cópia, roda as provas e mostra a mudança para você aceitar.</p><p><b>Coisa grande:</b> vira um trabalho do orquestrador, que já existe.</p></div></div></div>`,
  criar: () => `<div class="comp">${side("geral")}<div class="view job-view full">${hills(900, 260)}<div class="job-page"><h1>Que tipo de ajuda você repete?</h1><p>Conte com as suas palavras. Eu monto o modo e você confere antes de usar.</p><textarea class="goal">Me ajudar a estudar para concurso: explicar curto, fazer perguntas e anotar o que eu errei.</textarea>
    <h2>Ficou assim</h2><table class="facts"><tr><td>Nome</td><td>Estudo</td></tr><tr><td>Como age</td><td>Explica em até 5 linhas e termina com uma pergunta</td></tr><tr><td>O que pode fazer</td><td>Conversar, ler a janela aberta e escrever no seu arquivo de erros</td></tr><tr><td>Quem pensa</td><td>A conta dos ajustes</td></tr><tr><td>Sempre pergunta antes de</td><td>Enviar, publicar, pagar ou apagar. Isto não muda em modo nenhum</td></tr></table>
    <div class="go-row"><button class="primary">Criar o modo Estudo</button><button class="quiet">Mudar algo</button></div></div><aside class="map"><div class="who-am">${face4("geral", 125)}</div><p>Um modo é um arquivo simples, que dá para copiar para outro computador.</p></aside></div></div>`,
};
function show(next) {
  tela = TELAS[next] ? next : "trocar";
  $("passos").innerHTML = `<b>Protótipo</b>${Object.entries(TELAS).map(([id, n]) => `<button type="button" data-tela="${id}" ${id === tela ? "aria-current" : ""}>${n}</button>`).join("")}`;
  $("palco").innerHTML = VIEWS[tela](); walkTrail(); paint();
}
addEventListener("click", (e) => { const to = e.target.closest("[data-tela]")?.dataset.tela; if (to) show(to); });
addEventListener("submit", (e) => e.preventDefault());
show(tela);
