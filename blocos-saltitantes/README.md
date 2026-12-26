# Blocos Saltitantes v1.0.2 — Starling (Minecraft Rust no Android)

Blocos com física de desenho animado: ao colocar, o bloco **GIRA uma volta
inteira e assenta** (Twirl); minerando o bloco real fica sozinho com as rachaduras e um mini-efeito sai na base a cada golpe;
ao quebrar, amassa e estoura em lascas 3D do próprio bloco ou gira e some.
Só visual — não muda drops, física nem regras do jogo.

**Crédito:** reimplementação **original**, escrita do zero para a API do
Starling, inspirada no comportamento do mod Fabric **Snappy Blocks, de
Profet**. Nenhum código, ícone, texto ou asset do original foi usado.
Código e ícone próprios, de Artur. Licença MIT.

## Correção da v1.0.2

Minerando no **sobrevivência**, apareciam dois blocos: a cópia deformada
dentro/sobre o bloco real com rachaduras (ao colocar estava normal). A
v1.0.1 tentou esconder o bloco real uma vez só durante a escavação e
**não resolveu no aparelho** — o esconder via `section_visibility`
durante a mineração não se mostrou confiável nesta API. A v1.0.2 remove
a cópia deformada ao minerar: fica **um bloco só**, o real, com as
rachaduras legíveis, e só um mini-efeito do estilo escolhido sai na
base a cada golpe (faíscas no Pixelada; mini fogo/shock no Cartoon/
Anime). Troca declarada: Pulse/Shake/Wobble não deformam mais o bloco
minerando — agora dosam o tamanho do mini-efeito. Ao colocar nada muda;
ao quebrar, lascas 3D + animação na base continuam. Parar no meio não
precisa restaurar nada: o bloco nunca saiu do lugar.

**Teste:** remova/desmarque a 1.0.1, importe só a 1.0.2 (Gelatina
desmarcado), um Compile, Restart now, Resolução Viva em Nativo. Repita
a cena do vídeo: minere areia no survival até quebrar conferindo um
bloco só com rachaduras; pare no meio e confira o bloco normal; repita
no criativo e nos três estilos (Pixelada, Cartoon, Anime), e coloque/
quebre conferindo que continua igual.

## Três estilos de partículas

Nas configurações do mod, **Estilo das partículas**:

- **Pixelada** (padrão) — lascas e chips no estilo do jogo.
- **Cartoon** — explosão de fogo cartoon animada em quadros, contida na
  base do bloco: fumaça saindo de baixo quando ele cai e assenta, sem
  esconder o bloco girando.
- **Anime** — shock elétrico azul animado em quadros, contido na base:
  núcleo brilhante, raios pontudos e fumaça cinza ao assentar.

No Cartoon e no Anime não sai nenhuma partícula solta do jogo — só a
animação desenhada e, ao quebrar, as lascas cúbicas 3D do próprio bloco.

## Efeitos e opções

- Ao colocar: **Twirl** (gira e assenta), **Pop** ou **Drop** (cai quicando).
- Minerando: mini-efeito na base a cada golpe; o bloco real fica sozinho com as rachaduras.
- Ao quebrar: **Burst** (amassa e estoura em lascas) ou **Twirl**.
- Presets **Calm / Default / Lively**, intensidade 50–150% e
  **movimento reduzido**.
- Sem item e sem tecla: funciona sozinho, tudo nas configurações do mod.

## Como instalar

1. Baixe `blocos_saltitantes-1.0.2.smod` nas
   [Releases](https://github.com/Turco444/Meus-mods-Starling/releases).
2. No Starling, **Options > Mods** > importe o arquivo e deixe marcado
   (remova/desmarque versões antigas do mod, se tiver).
3. Toque em **Compile** (precisa de internet) e depois em **Restart now**.
4. Ajuste em **Options > Mods > Blocos Saltitantes > Configurações**.

> Mod nativo roda como parte do jogo: só instale de fontes em que você
> confia. O código-fonte está nesta pasta.

Não é produto oficial do Minecraft, nem afiliado à Mojang ou à Microsoft.
