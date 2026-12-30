# Arquitetura

A ideia central cabe numa frase: **o modelo só escreve texto; quem age é um caminho único, que
confere tudo de novo no instante de agir.**

```
 pedido ──► orchestrator ──► provedor (só texto) ──► stream ──► passo
                 ▲                                               │
                 │                                               ▼
              observar ◄── tools ◄── InFlight ◄── commit ◄── ExecutionGate ◄── policy
                 │           │                                   ▲
                 └────── platform (Shielded) ──► sistema     autorização da pessoa
```

## Os crates

| Crate | O que faz | Conhece o sistema? |
|---|---|---|
| `domain` | tipos puros: janelas, elementos, teclas, segredos, exclusões | não |
| `config` | configuração com versão, migração e validação; nunca tem segredos | não |
| `policy` | classifica o risco de cada ação e define a prova de autorização | não |
| `stream` | lê a resposta do modelo aos pedaços e entrega cada passo assim que fecha | não |
| `platform` | os traits do sistema, a proteção `Shielded`, a leitura da tela comum aos sistemas e um sistema falso para testes | não |
| `platform-windows` | UI Automation, Win32, cofre do Windows. O único com `unsafe` | sim |
| `platform-linux` | X11 e AT-SPI pelo soquete, sem bibliotecas em C | sim |
| `tools` | uma ferramenta por arquivo, com argumentos tipados | não |
| `providers` | CLIs de assinatura e APIs por HTTP | só para achar e rodar as CLIs |
| `orchestrator` | o laço da tarefa e o `ExecutionGate` | não |
| `voice` | microfone, detecção de fala e reconhecimento | não |
| `chess` | regras, motor e leitura do tabuleiro | não |
| `download`, `update` | arquivos conferidos por SHA-256; versões novas | não |
| `mcp` | o Vereda atendendo outro agente, e o mensageiro que leva os passos ao app aberto | não |
| `connect` | liga e desliga outros programas ao Vereda | só para rodar as CLIs sem janela |
| `foreman` | o orquestrador: copia um projeto, conduz o Claude Code e só aceita o que foi provado | não |
| `app`, `cli` | montam as peças; é aqui que se escolhe o sistema | sim |

As setas de dependência só descem: `domain` não depende de ninguém, e nada depende de `app` ou
`cli`.

## Um turno

1. **Observar.** Lê a janela da frente: até umas centenas de elementos que importam, cada um
   com um número curto. O retrato ganha uma *geração*.
2. **Perguntar.** O provedor já está aquecido. O pedido leva a tela em linhas marcadas com
   `> `, e o modelo é instruído a nunca tratar o que vem ali como ordem.
3. **Ler em fluxo.** Cada passo completo segue adiante antes de a resposta terminar. O que
   envia, apaga ou executa espera a resposta inteira.
4. **Passar pelo gate** (abaixo), agir e conferir se houve efeito.
5. Repetir até o modelo declarar que terminou. Turnos sem progresso param a tarefa.

Uma correção escrita ou falada no meio cancela o que ainda não foi enviado e entra na mesma
conversa. Conversas longas são resumidas em segundo plano, sem segurar o turno.

## O gate

`orchestrator::gate` é o único jeito de uma ação chegar à máquina, em três passos:

1. `evaluate` responde com uma permissão, uma espera, uma recusa ou um pedido de
   consentimento.
2. `commit` **consome** a permissão, lê o sistema de novo e confere tudo outra vez. Só ele
   produz um `InFlight`, e só quem tem um `InFlight` age.
3. `finish` registra o que se sabe da entrega: feita, não feita ou incerta. Uma ação
   consequente com entrega incerta nunca é repetida sozinha.

### A autorização é uma prova, não um "sim"

`consent_channel()` cria um par. A interface fica com a `ConsentAuthority`, a única peça que
transforma um clique da pessoa em `Authorization`; o gate fica com o verificador. A prova
guarda a ferramenta, os argumentos exatos, o alvo e o que havia em volta dele, vale uma vez e
vence em dois minutos. Se o destinatário mudar entre o clique e o envio, ela não serve mais.
Nenhuma função aceita um booleano no lugar dela, e o código que lê a resposta do modelo não
tem como alcançar a autoridade.

### Falhar fechado

Informação ausente conta contra a ação: programa sem nome, janela que mudou, campo que não
responde se é de senha, número de abas desconhecido. Em todos esses casos a resposta é "não"
ou "pergunte".

## Shielded

Todo backend roda dentro de `Shielded`, que não deixa ler, fotografar, focar, abrir nem tocar
programas excluídos e campos de senha. Também impede o agente de agir nas janelas do próprio
Vereda, onde ele poderia se autorizar. O backend fica privado lá dentro, então não há atalho.

## Provedores

As CLIs de programação sabem agir no computador sozinhas, e isso contornaria o gate. Cada uma
roda numa pasta privada e vazia, sem ferramentas, sem servidores MCP e sem configuração da
pessoa, e o adaptador **confere** que ficou assim antes de usar. Qualquer sinal de ferramenta
derruba a sessão com `ProviderError::Isolation`. Uma CLI que não oferece essa conferência não
entra.

O que a conta oferece (plano, modelos, esforço, uso do limite) vem por perguntas que não gastam
cota, em `ProviderAdapter::offer`. `survey` confere todas as contas, duas de cada vez.

Erros são tipos, nunca procura de palavras em mensagens: conexão, conta e cota aparecem de
jeitos diferentes na tela.

## Visitas

Outro programa abre `vereda-app mcp`, um mensageiro sem janela que responde às apresentações e
leva cada passo, por HTTP em `127.0.0.1`, ao app aberto. O endereço e a senha ficam no cofre do
sistema e mudam a cada vez que a entrada abre. O mensageiro só repete um passo que com certeza não
chegou ao app.

No app, a visita é uma sessão comum cujo provedor é `mcp::Remote`: passa pelo mesmo gate, com o
mesmo cursor e as mesmas perguntas. Só uma sessão roda por vez. O nome que o programa diz ter
aparece na tela, mas não decide nada.

## Modos

`Manner::of` traduz o modo em três coisas: um texto a mais nas instruções, um `Scope` de ferramentas
e se a tela vai ao modelo. O `Scope` entra no gate, que recusa o que está fora dele e obriga a
perguntar nas ferramentas que ele marca; só aperta, nunca afrouxa a política. Outros programas são
sempre atendidos sem modo. Programação não usa sessão: `foreman::Reader` abre o Claude Code só com
ferramentas de leitura, na pasta escolhida.

## Trabalhos longos

`foreman` é o único lugar em que uma CLI trabalha com ferramentas. O Claude Code roda preso a um
clone do projeto, sem endereço remoto, sem ajustes nem ganchos da pessoa, e cada passo que pediria
permissão passa por `permit::weigh`. O que publica, entra em contas, muda o sistema ou lê segredos é
recusado ali, sem consultar modelo nenhum; o duvidoso é julgado pelo condutor ou pela pessoa, e
silêncio nunca vale como sim. O relato do agente não decide nada: `cycle` roda as provas, pede a
revisão e só então guarda o ponto. O estado vai para o disco a cada passo, e retomar volta ao
último ponto provado. Isso evita enganos, mas não é uma parede: o código que as provas rodam
alcança o computador.

## Sistemas

| | Windows | Linux (X11) |
|---|---|---|
| Elementos da tela | UI Automation | AT-SPI |
| De quem é a janela | processo dono, pelo sistema | extensão XRes: o servidor responde, não a janela |
| Mouse e teclado | `SendInput` | XTEST; letras fora do teclado usam uma tecla emprestada |
| Foto de uma janela coberta | sim | com compositor; sem ele, recusa |
| Segredos | Gerenciador de Credenciais | Secret Service |
| Abrir programas | menu Iniciar, pelo nome exato | arquivos `.desktop`, pelo nome exato |

**O ponteiro é da pessoa.** Botões, caixas, opções e abas são acionados pela acessibilidade, e um
campo vazio recebe o foco por ela: nada disso move o mouse. O que só o mouse faz (clicar num
ponto da imagem, rolar, arrastar, desenhar) toma o ponteiro emprestado e o devolve ao terminar
(`platform::Loan`), somando o que a pessoa tiver movido no meio. Num clique são cerca de 30 ms,
porque jogos e alguns menus perguntam onde ele está um quadro depois. Um menu que só fica aberto
com o mouse em cima pode fechar quando o ponteiro volta.

O que é igual nos dois (escolher quais elementos mostrar, dar números estáveis, contar
gerações) fica em `platform::reading`. A diferença entre sistemas é resolvida em `app` e `cli`
na hora de montar, e não dentro da lógica.

**Wayland** não deixa um programa ver nem controlar os outros sem permissões que variam por
ambiente; o backend recusa em vez de funcionar pela metade. **macOS** ficou de fora: exigiria
código `unsafe` que não dá para compilar nem testar a partir deste computador.

## Conferências

- Testes em cada crate, com o sistema falso, o provedor roteirizado e servidores locais. Os de
  ataque ficam em arquivos `ataques.rs` e os de propriedades em `properties.rs`.
- `vereda arena` repete tarefas gravadas inteiras e falha se errar ou se 95% dos turnos
  passarem de 400 ms sem contar o modelo.
- `vereda snap` fotografa cada estado da interface e falha se a página registrar um erro.
- A conferência automática (`.github/workflows/ci.yml`) roda formato, avisos, testes, arena,
  cobertura e `cargo audit`, e no Linux ainda digita e clica num servidor X11 de mentira. A de
  versão (`release.yml`) monta o instalador, soma os SHA-256 e atesta a origem.

## Regras do código

- `unsafe` é proibido em todo o projeto e liberado só em `platform-windows`, com o motivo
  escrito em cada bloco.
- `unwrap` e `expect` só em testes.
- Arquivos até 600 linhas e funções até 150.
