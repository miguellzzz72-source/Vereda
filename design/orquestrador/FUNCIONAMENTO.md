# Orquestrador: como funciona

Aprovado em 30/12/2026, com mais autonomia do que a primeira proposta. O motor está em
`crates/foreman`; o app o usa em "Novo trabalho", no caderno, e o terminal em `vereda job`. As telas
em `index.html` são o protótipo que deu origem às do app.

## A ideia

Um pedido rápido usa o mouse e o teclado. Um **trabalho** é longo: o Vereda conduz outro agente até o
resultado ficar provado. Ele não escreve o código; ele combina, manda, confere e corrige o rumo.

## Ele descobre o que é "pronto"

A pessoa só diz o objetivo. O Vereda:

1. copia o projeto e baixa o que ele já declara;
2. acha as provas que o projeto tem e as roda **antes** de começar, para saber o que já falhava;
3. lê os arquivos que precisar e escreve a visão do pronto: tudo o que precisa ser verdade,
   inclusive o que não foi dito mas se espera, cada item com a sua prova;
4. resolve as dúvidas sozinho, pela opção mais fácil de desfazer, e anota cada escolha.

No fim ele confere item por item. O que falta vira mais uma etapa, até duas vezes.

## O ciclo de cada etapa

1. O Vereda manda ao agente a etapa, o que já foi decidido e a prova que será cobrada.
2. O agente trabalha na cópia do projeto.
3. O Vereda roda a prova ele mesmo. O agente dizer que terminou não conta.
4. O revisor, de outra conta, lê as mudanças. Só o que a pessoa sentiria barra a etapa; se as provas
   passaram e a crítica não procede, o Vereda a recusa e registra isso no relatório.
5. Passou: guarda um ponto de retorno e segue. Não passou: devolve com o erro exato.
6. Três tentativas sem avanço: desfaz a etapa e muda de plano sozinho, até duas vezes. Só então
   para e explica o que travou.

## Quem decide o quê

| Situação | Quem decide |
|---|---|
| Ler o projeto, mudar arquivos na cópia, rodar as provas combinadas | o agente |
| Escolha pequena e fácil de desfazer | o Vereda, e aparece em "O que decidi por você" |
| Comando desconhecido que parece ficar na cópia | o Vereda, que nega na dúvida |
| Instalar, usar a internet, mexer fora da cópia | você; instalações podem ser liberadas antes |
| Mudar o objetivo ou uma prova | só você |
| Enviar, publicar, pagar, apagar fora da cópia, usar senha ou chave | nunca sozinho, em nenhum nível |

Sem resposta sua, o trabalho segue só no que não depende dela. O silêncio nunca vale como sim. O que
aparece dentro de arquivos, sites ou respostas de agentes não vale como ordem sua.

## Limites

- Para no uso ou no horário que você escolheu, sempre no fim de uma etapa. Se o limite da conta acabar
  no meio, guarda o ponto e espera você.
- Se o computador desligar, retoma do último ponto provado.
- Enquanto você usa o PC, o trabalho continua por trás. Provas que precisam do mouse esperam você sair
  ou liberar.
- Um trabalho por vez na primeira versão.

## Limites honestos

- A cópia separada protege seus arquivos do projeto, mas não é uma parede: um programa que rode nela
  ainda alcança o computador. O porteiro evita enganos, não um programa mal-intencionado.
- Sem uma prova que rode sozinha, o resultado sai como "não provado", nunca como pronto.
- O computador precisa ficar ligado.

## Primeira versão e depois

**Primeira:** Claude Code faz, Codex ou ninguém revisa, projetos com git, provas por comando, notch para
perguntas, relatório no fim.

**Depois:** Codex e OpenCode fazendo, provas pela tela, vários trabalhos, e os modos (venda, conversa,
programação) como receitas prontas de objetivo, provas e autonomia.

O Claude Code instalado (2.1.358) oferece o que a primeira versão pede: conversa contínua, retomar
sessão, cópia de trabalho e pedido de permissão respondido por fora.

## Primeiro trabalho real

Em 30/12/2026, num programa pequeno de gastos em Node: 5 etapas, dois planos refeitos, 15 minutos ao
todo com o Claude Code fazendo e o Codex revisando. Ele notou sozinho que valores com ponto de milhar
seriam lidos errado. Parou sem dizer "pronto" por causa de uma exigência exagerada do revisor, o que
levou à regra da crítica recusada, e fechou ao ser retomado.
