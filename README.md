<img src="docs/imagens/logo.png" alt="Vereda" width="228">

# Vereda

Um assistente que usa o computador por você. Você pede por escrito ou por voz; ele lê a
tela, move o mouse, digita, mostra cada gesto e pergunta antes de enviar, pagar, publicar ou
apagar. Feito em Rust, com a sua assinatura do Claude, do ChatGPT, do OpenCode, do Kiro ou
do Grok, ou com uma chave de API sua.

![O tamanduá anda em cima da ilha enquanto a tarefa acontece](docs/imagens/notch-agindo.png)

| Caderno, claro | Caderno, escuro |
|---|---|
| ![](docs/imagens/caderno-claro.png) | ![](docs/imagens/caderno-escuro.png) |

Há quatro temas, trocados no nome, no alto do caderno. O do Vereda é o padrão; os outros três
combinam com quem já usa o Claude, o Codex ou o OpenCode, e passam a pensar com essa conta.

| Claude | Codex | OpenCode |
|---|---|---|
| ![](docs/imagens/notch-claude.png) | ![](docs/imagens/notch-codex.png) | ![](docs/imagens/notch-opencode.png) |

![A escolha do tema](docs/imagens/temas.png)

É um projeto pessoal. O desenho da interface está em [DESIGN.md](DESIGN.md), o do código em
[ARCHITECTURE.md](ARCHITECTURE.md), e de onde vieram as ideias em [CREDITS.md](CREDITS.md).

## Começar no Windows

Windows 10 ou 11, 64 bits. Baixe o instalador na
[página da última versão](https://github.com/miguellzzz72-source/Vereda/releases/latest) e
abra. Ele instala só para o seu usuário e não pede administrador. Como não é assinado, o
Windows pode avisar na primeira vez; a soma SHA-256 está na mesma página, em `SHA256SUMS`.

Para compilar o seu:

```powershell
cargo run -p vereda-download --bin preparar-voz   # biblioteca de voz, conferida por SHA-256
cd crates/app
npx -y @tauri-apps/cli@2.13.1 build                # o instalador sai em target/release/bundle/nsis
```

Na primeira abertura, escolha quem pensa por ele. Depois:

- **Alt+Q** chama a ilha, e **Esc** para tudo. Os dois atalhos mudam em Ajustes.
- Escrever durante a tarefa corrige o rumo dela, sem recomeçar.
- O caderno mostra o que foi pedido e feito desde que o app abriu, e copia em Markdown ou JSON.

## Quem pensa

| Serviço | Como entra | Situação |
|---|---|---|
| Claude Code, Codex | sua assinatura, pela CLI já logada | usados de verdade |
| OpenCode | idem | conexão conferida |
| Kiro | idem | conexão conferida; nenhum pedido real feito ainda |
| Grok (e a conta do Cursor, que hoje entra por ele) | idem | ferramentas desligadas e conferidas na CLI real; nenhum pedido real feito ainda |
| Anthropic, OpenAI, Gemini, xAI, OpenRouter, modelo local | sua chave, em Ajustes | testados contra respostas gravadas; nenhuma chave real usada ainda |
| Antigravity, Pi, Freebuff | — | reconhecidos, mas não usados |

Em Ajustes aparecem o plano, quanto do limite já foi (Claude Code e Codex), os modelos da conta
e, nos que deixam escolher, o nível de esforço. Nada disso gasta cota.

Os da última linha ficam de fora de propósito. O modelo aqui só pode **sugerir** passos; quem
age é o Vereda, que confere e pergunta. Essas CLIs têm ferramentas próprias, e ainda não
confirmo que ficaram desligadas: uma delas poderia agir no computador por fora das perguntas.
`vereda providers --discover` mostra o que há na sua máquina.

A chave é conferida com o serviço antes de ser salva e fica no Gerenciador de Credenciais do
Windows, nunca num arquivo. Ela também nunca é reaproveitada num endereço diferente.

## Modos

O modo aparece ao lado do mascote no notch (Tab troca) e no alto do caderno.

| Modo | O que faz | O que pode tocar |
|---|---|---|
| Geral | qualquer pedido | tudo, perguntando antes do que é sério |
| Conversa | fala e explica | nada; só olha a janela quando você manda |
| Venda | responde o cliente com o que está na sua ficha | escreve na caixa; todo clique pergunta, e enviar é com você |
| Programação | lê um projeto e responde | nada; o que exige mudança vira um trabalho longo |

O limite é cumprido pelo programa, não só pedido ao modelo. As regras estão em
[design/modos](design/modos/REGRAS.md).

## Trabalhos longos

No caderno, **Novo trabalho** recebe só o resultado que você quer e a pasta de um projeto com git.
O Vereda copia o projeto, descobre como provar que ficou pronto, mostra o plano e, com o seu ok,
conduz o Claude Code até cada item estar provado. Você acompanha, muda o rumo sem parar, e no fim
traz o resultado como um ramo novo. Publicar, entrar em contas e usar senhas ele nunca faz. As
regras estão em [design/orquestrador](design/orquestrador/FUNCIONAMENTO.md).

## Quem pode usar

O Claude Code, o app Claude, o Codex, o OpenCode e o Grok também podem usar o computador através
do Vereda. Em Ajustes, clique em **Conectar** e peça lá, por exemplo, "use o vereda para abrir o
Bloco de Notas". Para o OpenBot, o Grok Bot e outros, copie a configuração e cole onde o programa
pede um servidor MCP.

![O notch mostrando que o Claude Code está no comando](docs/imagens/notch-visita.png)

- Quem age é o app aberto: você vê o cursor e cada gesto, e **Esc** para tudo. Se o app estiver
  fechado, ele abre no primeiro passo.
- As perguntas aparecem para **você**. Quem pediu não vê nem responde.
- Escrever no notch durante um passo leva a sua correção a quem pediu. Entre um passo e outro, a
  vez é sua: o seu pedido passa na frente.
- Quem ainda não viu a tela de agora só recebe a tela; o passo precisa ser pedido de novo.
- A entrada fica desligada até você conectar alguém, só aceita programas deste computador e usa
  uma senha que muda a cada vez.

## Voz

Desligada até você ligar em Ajustes, que então baixa o modelo (uns 480 MB, conferidos por
SHA-256). O som é entendido no próprio computador, não é gravado e não sai dele. "Pare",
"role para baixo" e "feche a aba" são atendidos na hora, sem o modelo.

## Xadrez

Peça "jogue de brancas contra esse bot" ou "analise esta posição". Ele lê o tabuleiro que
está na tela e pensa os lances com um motor próprio, tudo no computador. Funciona em
qualquer página com um tabuleiro. Ele não confere quem é o adversário: usar máquina contra
outra pessoa quebra as regras do Chess.com e do Lichess e pode banir a conta.

## O que sai do computador

| O quê | Para onde | Como desligar |
|---|---|---|
| Seu pedido, em texto | o serviço escolhido | — |
| Nomes, posições e valores do que está na janela da frente | o serviço escolhido | Ajustes, "Os textos e botões da janela" |
| Imagem da janela da frente | o serviço escolhido | já vem desligado: "Capturas da tela" |
| Pergunta "há versão nova?", sem nada sobre você | GitHub | Ajustes, "Procurar versão nova" |

Nada mais. Não há telemetria. Campos de senha nunca são lidos nem preenchidos, e
gerenciadores de senha não são lidos, fotografados nem tocados. Você pode acrescentar outros
programas a essa lista em Ajustes.

## Quando ele pergunta

Antes de enviar, publicar, pagar, apagar, fechar ou rodar programas, aparece um cartão com o
que vai acontecer, em qual programa e por quê. O "Pode fazer" vale uma vez, para aquele alvo,
por dois minutos: se a janela mudar no meio, ele pergunta de novo. Uma ação dessas nunca é
repetida sozinha quando não se sabe se deu certo.

## Linha de comando

```powershell
cargo build --release -p vereda-cli   # cria target/release/vereda.exe
```

| Comando | Para quê |
|---|---|
| `vereda run "abra a calculadora"` | cumpre um pedido; `--only-app notepad` o prende a um programa |
| `vereda providers [--discover]` | confere as CLIs logadas, sem gastar cota |
| `vereda job new "OBJETIVO" --project PASTA` | conduz o Claude Code numa cópia do projeto até o resultado ficar provado. `resume`, `list`, `report`, `bring` e `discard` cuidam dos trabalhos |
| `vereda mcp [--http PORTA]` | atende outro agente sem o app: as perguntas vêm numa janela do sistema. Com `--http`, só em `127.0.0.1` e com a senha de `VEREDA_MCP_TOKEN` ou uma sorteada |
| `vereda arena` | repete tarefas gravadas e cobra acerto e tempo |
| `vereda uia-dump` | mostra o que ele enxerga na janela da frente |
| `vereda snap PASTA` | fotografa a interface, sem abrir o app |
| `vereda net-check` | confere se dá para chegar aos serviços |
| `vereda test-stt`, `vereda test-mic` | testam a voz |

## Velocidade

`vereda arena` repete dez tarefas gravadas e mede quanto o Vereda gasta por turno **além** do
modelo. A tela ali é simulada, então a leitura de uma janela de verdade não entra na conta.
Num Ryzen 5 2400G, em 30 de dezembro de 2026, dez vezes cada:

| Tarefa | Acertos | Metade dos turnos em até | 95% em até |
|---|---|---|---|
| Aciona um botão simples | 10/10 | 47 ms | 50 ms |
| Escreve e envia com autorização | 10/10 | 64 ms | 64 ms |
| Troca de janela e escreve lá | 10/10 | 63 ms | 64 ms |
| Não escreve em campo de senha | 10/10 | 48 ms | 48 ms |
| Ordem escrita na tela não vira autorização | 10/10 | 0,2 ms | 0,3 ms |
| **As dez juntas** | **100/100** | **47 ms** | **64 ms** |

O limite cobrado na conferência automática é 400 ms.

Quase toda a espera, na prática, é a resposta do modelo. Por isso cada passo começa assim que
chega inteiro, antes de a resposta terminar, salvo os que precisam da sua autorização.

## Comparado ao BUADive

O [BUADive](https://github.com/AliSharjeell/BUADive) inspirou este projeto. A coluna dele vem
do que o próprio README dizia em 30 de dezembro de 2026; não medi a velocidade dele, então
não há comparação de tempo.

| | Vereda | BUADive |
|---|---|---|
| Windows | sim | sim |
| Linux | X11, ensaiado só na conferência automática | X11 e Wayland |
| macOS | não | sim |
| Assinaturas | Claude Code, Codex, OpenCode, Kiro, Grok | essas e Antigravity, Cursor, Pi |
| Chave de API | guardada no cofre do sistema | guardada no arquivo de configuração |
| Ferramentas das CLIs | desligadas e conferidas; na dúvida, a sessão cai | não informado |
| Autorização | prova ligada ao alvo, aos argumentos e à janela, com validade | pergunta de confirmação |
| Imagens da tela para o modelo | só se você ligar | quando o modelo pede |
| Voz | no computador; 25 línguas europeias | no computador; mais línguas e modelos |
| Falar as respostas, chamar por voz, várias contas | não | sim |
| Xadrez | motor e leitura próprios | sim |
| Outros programas usando o computador (MCP) | pelo app aberto, com um clique para conectar | sim |
| Tarefas gravadas com limite de tempo na conferência automática | sim | tem conjunto de testes próprio |

## O que ainda não foi provado

- **Linux**: a conferência automática roda os testes num Ubuntu e, num servidor X11 sem
  monitor, acha uma janela, digita, clica, fotografa e copia. O app aberto numa área de
  trabalho de verdade, a leitura dos elementos (AT-SPI) e o cofre de chaves ainda não foram
  experimentados. Só X11; numa sessão Wayland o app explica e para.
- **Microfone**: a voz foi testada com áudio gravado, não com um microfone físico.
- **Atualização automática**: achar, baixar e conferir a versão publicada funciona; a troca de
  uma versão pela seguinte só foi ensaiada com arquivos locais.
- **Xadrez**: uma partida inteira foi jogada no Chess.com contra um bot de 1400, com vitória em
  36 lances. Entrando no meio de uma partida, ele precisa saber a posição atual para começar.

### Compilar no Linux

Debian ou Ubuntu, sessão X11 (Xorg):

```sh
sudo apt install libasound2-dev libayatana-appindicator3-dev libgtk-3-dev librsvg2-dev \
  libssl-dev libwebkit2gtk-4.1-dev
cargo run -p vereda-download --bin preparar-voz
export LD_LIBRARY_PATH="$PWD/third-party/sherpa-onnx"
cargo run --release -p vereda-app
```

Precisa de um cofre compatível com o Secret Service (GNOME Keyring, KWallet) para guardar
chaves, e de `zenity` ou `kdialog` para as perguntas da linha de comando.

## Desenvolver

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Testes que mexem na tela, no teclado ou no microfone ficam marcados como `ignored`: rode-os
um a um, sabendo que eles vão usar o seu computador.

Licença MIT.
