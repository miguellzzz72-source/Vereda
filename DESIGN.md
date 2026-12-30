# Design

O app é uma ilha preta no topo da tela, um cursor por cima de tudo e um caderno. A
pessoa escreve o que quer, vê cada gesto acontecer e pode mudar de ideia no meio.

O código da interface está em `crates/app/ui`. O estudo visual que deu origem a ele,
com todos os estados numa página, está em `design/mockup`.

## Princípios

1. **Uma peça que muda de forma.** A ilha nunca abre outra janela para falar: ela cresce,
   encolhe e volta ao repouso. O mascote mora nela, e sobe nela para trabalhar.
2. **Pixels para o que é vivo, serifa para o que é dito.** Mascote, migalhas e
   buritis são blocos. Tudo o que o agente diz é serifa editorial. A setinha é a exceção:
   lisa, preta, de cantos redondos e contorno branco, igual em todos os temas, para ser
   achada em qualquer fundo e não se confundir com o ponteiro da pessoa.
3. **O trabalho aparece.** O cursor chega ao alvo antes do gesto, e o mascote avança na
   trilha do caderno a cada gesto feito.
4. **Perguntar é um cartão, não um alerta.** O texto diz o que vai acontecer, em qual
   programa e por quê. Só um clique da pessoa libera.

## Temas

O Vereda tem cara própria: o tamanduá-mirim, o papel cor de areia e a trilha entre morros. Quem
prefere o Claude, o Codex ou o OpenCode troca de tema no nome, no alto do caderno, ou em Ajustes.

| Tema | Mascote | Papel | Ilha | Destaque |
|---|---|---|---|---|
| Vereda | tamanduá-mirim | areia | `#332a23` | `#e39a60` |
| Claude | Claude em pixels | marfim | `#1f1e1c` | `#d97757` |
| Codex | robô com rosto de terminal | cinza azulado | `#1b212a` | `#6899f8` |
| OpenCode | bloco de visor escuro | cinza quente | `#181b1f` | `#dcd9d4` |

- O tema muda o nome, o mascote, as cores e a seta. Se a conta que combina com ele estiver pronta,
  ela também passa a pensar; se não estiver, o caderno diz o que falta. Voltar a um tema traz o
  último modelo usado ali.
- Quem usa chave própria troca só a aparência: mudar de conta apagaria a chave do cofre.
- Em `tokens.css`, um tema define o matiz do papel (`--h`, `--t`), o destaque e a ilha. As luzes
  dos neutros são as mesmas em todos, então o contraste também é. O azul `#3898ec` existe só no
  anel de foco do teclado.
- O ícone do app é sempre o tamanduá, numa grade de 16 × 16.

## Tipografia

- **Newsreader** (serifa, até peso 500): títulos, estados e tudo o que o agente diz.
- **Hanken Grotesk** (sem serifa): interface e textos de apoio.
- **JetBrains Mono**: horários, durações e argumentos exatos.

As três são livres (SIL OFL 1.1) e vão embutidas em `crates/app/ui/fonts`.

## A ilha

| Estado | Forma | Mascote |
|---|---|---|
| Repouso | pílula com o nome | pisca, balança a cauda |
| Escrevendo | pílula larga com o campo | presta atenção |
| Ouvindo | "Ouvindo…" e cinco barras que seguem o volume da voz; o texto entra no lugar conforme é entendido | ergue o focinho |
| Entendido | pílula com a frase, por um instante | presta atenção |
| Pensando | cinco barras pulsam ao lado do estado | em cima da ilha, fareja o chão |
| Falando | cartão, texto escrito aos poucos | fala |
| Agindo | pílula com o gesto e um bloco por ação feita | em cima da ilha, segue as formigas |
| Perguntando | cartão com "Pode fazer" e "Não faça" | em pé, de braços abertos |
| Pronto | cartão com o resumo | em cima da ilha, comemora |
| Problema | cartão com o motivo e o que fazer | baixa a cabeça |

A coluna do mascote descreve o tamanduá. O robô do Codex lê num tablet, digita num notebook e
pula; o bloco do OpenCode passeia e conta tudo com os olhos. O Claude trabalha dentro da ilha.

Em repouso ela tem 34 px de altura e fica a 5 px do topo. Durante uma tarefa desce 50 px, para
o mascote caber em cima, e só volta no fim. Fora do desenho da ilha e do mascote, o clique
passa para o programa de baixo.

## A voz

Com a voz ligada, o atalho de chamar abre o microfone; de novo, fecha. Começar a digitar
troca para o campo sem perder a primeira letra, e clicar na ilha sempre abre o campo.
Falar no meio de uma tarefa a segura até a frase terminar, e a frase vira correção.

"Pare", "esconda o painel", "role para baixo" e "feche a aba" são atendidos na hora, sem o
modelo. As frases de cada língua ficam em `crates/voice/rules`. Um arquivo no mesmo formato
em `%APPDATA%\Vereda\idiomas` acrescenta outra língua, que também precisa constar em
`languages` na configuração.

O som é entendido nesta máquina, não é gravado e não sai dela. Só o texto vai ao provedor.

## Versão nova

O app pergunta ao GitHub uma vez por dia se há versão nova, baixa e confere o SHA-256. A ilha
oferece cada versão uma vez só, em repouso; quem recusa encontra o botão nos ajustes. Nada é
instalado sem o clique da pessoa, e a procura pode ser desligada.

## Chave própria

Em Ajustes, a linha "Chave própria" se abre no lugar: serviço, modelo e chave, com um único
botão. A chave é conferida antes de ser guardada, e o erro diz se foi a chave, o endereço ou a
conexão. Depois de guardada ela nunca volta a aparecer; só dá para trocar ou esquecer.

## Fotografias

`vereda snap docs/imagens` refaz as imagens do README a partir da interface de verdade, com
dados de exemplo e sem abrir o app. Se a página registrar um erro, o comando falha.

## Mascote

Cada tema tem o seu. Nos ajustes dá para trocar por outro em qualquer tema: o Broto, o
joão-de-barro ou uma imagem própria, que ficam sempre dentro da ilha.

Os desenhos são grades de letras em `vereda.js`, `robots.js`, `mascot.js` e `sprite.js`. Cada
quadro nasce de uma descrição curta da pose, e um quadro igual ao anterior não é redesenhado.
Um pixel do desenho ocupa um número inteiro de pixels da tela.

## Trabalhos

"Novo trabalho" pergunta o mínimo: o resultado e a pasta. A mesma página conta a história inteira,
do plano ao que foi provado, e só muda o que está nela conforme o trabalho anda. A caixa escura
mostra a última ordem dada ao agente e o que ele faz agora. "Fica com você" é sempre o que só a
pessoa pode fazer. No notch aparecem as perguntas e o aviso de fim, sem interromper quem está usando.

## Trilha

À direita do caderno, morros em curvas de nível e uma trilha até os buritis. Ninguém sabe
quantos gestos faltam, então cada um avança menos que o anterior; só o fim chega lá.

## Movimento

- Mudança de forma: 260 ms, com desaceleração. Troca de texto: 160 ms.
- Cursor: até 230 ms, em arco. O gesto espera o tempo definido pelo perfil de latência.
- Mascote: 12 quadros por segundo.
- Com "reduzir movimento" no sistema, tudo fica parado ou troca de imediato. Em Ajustes,
  "Animações" pode contrariar o sistema, para mais ou para menos.
