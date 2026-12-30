# Design

O app é uma ilha preta no topo da tela, um cursor por cima de tudo e um caderno. A
pessoa escreve o que quer, vê cada gesto acontecer e pode mudar de ideia no meio.

O código da interface está em `crates/app/ui`. O estudo visual que deu origem a ele,
com todos os estados numa página, está em `design/mockup`.

## Princípios

1. **Uma peça que muda de forma.** A ilha nunca abre outra janela para falar: ela cresce,
   encolhe e volta ao repouso. O mascote anda dentro dela, nunca é trocado.
2. **Pixels para o que é vivo, serifa para o que é dito.** Mascote, cursor, migalhas e
   ninho são blocos. Tudo o que o agente diz é serifa editorial.
3. **O trabalho aparece.** O cursor chega ao alvo antes do gesto, e o ninho do caderno
   cresce com os gestos feitos.
4. **Perguntar é um cartão, não um alerta.** O texto diz o que vai acontecer, em qual
   programa e por quê. Só um clique da pessoa libera.

## Cores (`tokens.css`)

| Papel | Claro | Escuro |
|---|---|---|
| Página | `#f5f4ed` | `#1c1b19` |
| Superfície | `#faf9f5` | `#262523` |
| Texto | `#141413`, `#3d3d3a`, `#5e5d59`, `#75736b` | `#faf9f5`, `#dedbd0`, `#b0aea5`, `#98958a` |
| Terracota | `#c96442` | `#d97757` |
| Fundo de botão | `#b5532f` | `#b9572f` |

A ilha é sempre `#1f1e1c`, com terracota `#d97757`, nos dois temas. Todo neutro tem
subtom amarelo-marrom. O azul `#3898ec` existe só no anel de foco do teclado.

A terracota de botão é mais escura que a da marca para o texto claro ficar legível.

## Tipografia

- **Newsreader** (serifa, até peso 500): títulos, estados e tudo o que o agente diz.
- **Hanken Grotesk** (sem serifa): interface e textos de apoio.
- **JetBrains Mono**: horários, durações e argumentos exatos.

As três são livres (SIL OFL 1.1) e vão embutidas em `crates/app/ui/fonts`.

## A ilha

| Estado | Forma | Mascote |
|---|---|---|
| Repouso | pílula com o nome | pisca e respira |
| Escrevendo | pílula larga com o campo | levanta os braços |
| Pensando | cinco barras terracota pulsam ao lado do estado | desvia o olhar |
| Falando | cartão, texto escrito aos poucos | fala |
| Agindo | pílula com o gesto e um bloco por ação feita | alterna os pés |
| Perguntando | cartão com "Pode fazer" e "Não faça" | levanta os braços |
| Pronto | cartão com o resumo | pula |
| Problema | cartão com o motivo e o que fazer | murcha |

Em repouso ela tem 44 px de altura e fica sob uma aba central fosca. Fora do desenho da
ilha, o clique passa para o programa de baixo.

## Mascote

O mascote padrão é o Claude em pixels, com corpo terracota, braços curtos e quatro pés.
Nos ajustes também é possível escolher o Broto, o joão-de-barro ou uma imagem própria.

## Movimento

- Mudança de forma: 380 ms, com desaceleração. Troca de texto: 240 ms.
- Cursor: até 230 ms, em arco. O gesto espera o tempo definido pelo perfil de latência.
- Mascote: 12 quadros por segundo.
- Com "reduzir movimento" no sistema, tudo fica parado ou troca de imediato.
