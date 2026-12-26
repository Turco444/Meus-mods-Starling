# Meus mods para o Starling

Mods originais do **Artur** para o **Starling** (Minecraft Rust no Android,
arm64-v8a). Código e assets próprios, escritos para a API do Starling.

## Mods

| Mod | Versão | O que faz |
| --- | --- | --- |
| [Blocos Saltitantes](blocos-saltitantes/) | v1.0.2 | Ao colocar, o bloco gira uma volta inteira e assenta (Twirl); minerando fica um bloco só com as rachaduras e mini-efeito na base (correção da duplicação no sobrevivência) e ao quebrar estoura em lascas 3D. Três estilos de partículas: Pixelada, Cartoon (fogo cartoon na base) e Anime (shock elétrico azul). |
| [Zoom Cinematográfico](zoom-cinematografico/) | v0.1.0 | Zoom estilo câmera profissional: segure para aproximar com lâminas de íris fechando, vinheta, marcas de foco e leitura da ampliação. |
| [Câmera na Mão](camera-na-mao/) | v0.1.0 | Câmera como segurada na mão: respiração, balanço ao andar, tranco ao pular/cair e outros efeitos, cada um com liga/desliga e intensidade. |

## Como instalar

1. Baixe o arquivo `.smod` do mod (veja a nota abaixo).
2. No Starling, vá em **Options > Mods** e importe o arquivo, deixando-o marcado.
3. Toque em **Compile** (precisa de internet) e depois em **Restart now**.
4. Confira em **Options > Mods**: o mod deve mostrar **Configurações**, sem o aviso "Não compilado".

> Mod nativo roda como parte do jogo: só instale de fontes em que você confia.
> O código-fonte de cada mod está na pasta dele neste repositório.

## Sobre os arquivos `.smod`

Este repositório guarda o **código-fonte** (texto). Os arquivos binários
`.smod` prontos para importar **não vão no commit** — eles são publicados
como anexo nas **Releases** deste repositório (ou peça ao Artur). Sem o
`.smod`, dá para compilar a partir da fonte com as ferramentas do Starling.

## Créditos e inspirações

- **Blocos Saltitantes**: reimplementação original inspirada no comportamento
  do **Snappy Blocks**, de **Profet**. Nenhum código ou asset do original foi usado.
- **Câmera na Mão**: reimplementação original inspirada no comportamento do
  **Handycam**, de **vercim** (LGPL-3.0-only). Nenhum código ou asset do original foi usado.
- **Zoom Cinematográfico**: criação original do Artur.

Não é produto oficial do Minecraft, nem afiliado à Mojang ou à Microsoft.

## Licença

[MIT](LICENSE) — uso, cópia e modificação livres, mantendo o aviso de copyright.
