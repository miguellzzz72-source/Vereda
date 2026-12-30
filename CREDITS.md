# Créditos

**Inspiração conceitual.** O comportamento do produto foi estudado no BUADive
(https://github.com/AliSharjeell/BUADive, MIT): notch no topo, cursor visível, caderno com
a linha do tempo e correção durante a tarefa. Nenhum código, texto, prompt ou imagem dele
foi copiado.

**Xadrez.** A ideia de jogar no tabuleiro que está na tela também veio de lá. A leitura do
tabuleiro e o motor foram escritos para este projeto: não usam Stockfish nem trazem
desenhos de peças de nenhum site.

**Fontes**, sob a SIL Open Font License 1.1 (https://openfontlicense.org): Newsreader,
Hanken Grotesk e JetBrains Mono.

**Voz.** O reconhecimento usa o modelo Parakeet TDT 0.6B v3, da NVIDIA, sob a CC BY 4.0
(https://creativecommons.org/licenses/by/4.0/), convertido para ONNX de 8 bits pelo projeto
sherpa-onnx. A detecção de fala usa o Silero VAD (MIT). Os dois rodam com o sherpa-onnx 2.0.4
(Apache 2.0) e o ONNX Runtime (MIT). O app baixa os modelos só quando a pessoa liga a voz.
