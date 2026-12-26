# Blocos Saltitantes v0.1.2 — Starling 0.9.3 (Android arm64-v8a)

Blocos com física de desenho animado: ao colocar, o bloco **GIRA uma volta
inteira e assenta** (Twirl, o padrão); minerando ele incha/treme/balança a
cada golpe; ao quebrar, amassa e estoura em lascas ou gira e some.

**Crédito:** reimplementação **original**, escrita do zero para a API do
Starling, inspirada no comportamento do mod Fabric **Snappy Blocks, de
Profet** (All Rights Reserved). Nenhum código, ícone, texto ou asset do
original foi usado — só o comportamento e as opções, recriados a partir da
descrição pública. Código e ícone próprios, de Artur.

## Como instalar e testar (um Compile só)

1. Importe `blocos_saltitantes-0.1.2.smod` mantendo os outros mods marcados.
2. **Desmarque o Bloco Gelatina** para o primeiro teste (os dois animam
   colocar/minerar/quebrar e juntos duplicam o efeito). Boa Colocação e
   Poeira de Obra também somam partículas/animação no mesmo momento —
   desligue os equivalentes se quiser ver o Saltitantes puro.
3. Compile uma vez (com internet) e toque em **Restart now**.
4. Deixe a **Resolução Viva em Nativo** neste teste, para o upscale não
   esconder um eventual bloco duplo.
5. Coloque um bloco: ele deve **girar e assentar**, um bloco só, sem
   piscar nem bloco duplo atrás. Coloque rápido vários seguidos.
6. Nas configurações do mod, troque o estilo ao colocar para **Pop** e
   depois **Drop** e coloque de novo.
7. Minere um bloco duro (pedra): ele incha a cada golpe (Pulse); troque
   para Shake e Wobble. Solte no meio: ele assenta de volta. Confira se a
   rachadura do jogo aparece sobre o bloco animado — se não aparecer, me
   conta (é o limite conhecido abaixo).
8. Quebre até o fim: amassa e estoura em lascas cúbicas + chips + faíscas
   brancas. Troque o estilo ao quebrar para **Twirl**. Quebre um baú:
   parado ao colocar/minerar, encolhe ao quebrar.
9. Drops: quebre blocos e veja o saltinho de poeira do item que cai e a
   poeira do pouso (o item real segue o jogo; o fantasma é só poeira).
10. Teste **Intensidade** 0,5 e 1,5, **Movimento reduzido** ligado (menor,
    sem saltinho), preset **Calm** e **Lively**, com e sem shader.

Se algo falhar, manda vídeo da cena exata (colocar girando é a principal)
e diz: bloco único ou duplo? piscou? rachadura apareceu minerando?

## Configurações (pt-BR/en, nas opções do mod)

- **Geral:** ligado/desligado, preset Off/Calm/Default/Lively,
  intensidade 50–150%, movimento reduzido (menor, sem hit-stop, sem
  saltinho).
- **Colocar:** ligar/desligar, estilo Pop/Twirl/Drop (padrão Twirl),
  velocidade 50–200%.
- **Minerar:** ligar/desligar, estilo Pulse/Shake/Wobble, velocidade,
  força 50–150%.
- **Quebrar:** ligar/desligar, estilo Burst/Twirl, velocidade, força.
- **Partículas:** chips do material, faíscas brancas, efeito ao colocar
  Bits/Poof/Shockwave/Explosion/desligado + força, partículas cúbicas 3D.
- **Drops:** saltinho ligado/desligado, estilo Hop/Slime/Tumble.
- **Som:** boing discreto ao colocar/quebrar.

O preset multiplica a amplitude por cima das outras opções (Calm ≈ 55% e
sem hit-stop/saltinho; Lively ≈ 135%; Off desliga tudo) — a API lê as
configurações mas não escreve nelas, então o preset não reescreve os
sliders. Nenhum item registrado, nenhuma tecla: sem colisão com Replay
Vivo, Lembrança, Reprise, Camada a Camada, Zoom ou Iris.

## Tabela de fidelidade Snappy Blocks → Blocos Saltitantes

| Snappy Blocks | Blocos Saltitantes | Estado |
|---|---|---|
| Presets Off/Calm/Default/Lively | Multiplicador de amplitude + cortes do Calm | Aproximado (não reescreve sliders) |
| Geral on/off, intensidade | Interruptor + 50–150% | Igual |
| Movimento reduzido (menor, sem hit-stop, sem hop) | Amplitude 45%, sem hit-stop, sem saltinho | Igual |
| Colocar Pop (overshoot) | Pop com overshoot, assenta exato 1.0 | Igual |
| Colocar Twirl (gira ao colocar) | Volta inteira com overshoot + saltinho + hit-stop, padrão | Igual |
| Colocar Drop (cai com wobble) | Cai ~0,85 bloco, pousa e quica amassando | Igual |
| Velocidade de colocar/quebrar/minerar | 50–200% nos três | Igual |
| Força de minerar/quebrar | 50–150% nos dois | Igual |
| Minerar Pulse/Shake/Wobble | Incha/treme por golpe (estágio da rachadura), balança em loop | Igual |
| Rachadura do jogo sobre o bloco | A cópia animada não tem overlay de rachadura na API; o Pulse marca o progresso | Aproximado — confirmar no teste |
| Quebrar Burst (amassa e encolhe) | Amassa, encolhe e some | Igual |
| Quebrar Twirl (gira e some) | Volta e meia encolhendo, com saltinho | Igual |
| Chips maiores quicando sobre as vanilla | Chips do material fora do cubo, voando p/ fora e p/ cima | Igual |
| Faíscas brancas ao quebrar, poucas ao minerar | End-rod + poeira branca; 3 por golpe | Igual |
| Efeito ao colocar Bits/Poof/Shockwave/Explosion + força | Os quatro + força 50–200% | Igual |
| Partículas 3D cúbicas | 8 lascas texturizadas saltando/tombando | Igual |
| Drops saltam, quicam/amassam ao pousar (Hop/Slime/Tumble), poeira ao pousar | Fantasma de poeira no arco do saltinho + poeira do pouso; o item real não é movido | Aproximado |
| Juntar pilhas desliza | Sem hook de cliente para a fusão de itens | Impossível nesta API |
| Coletar voa para a hotbar | Sem posição do item ao coletar no singleplayer (`client_take_item_entity` é só cliente de servidor e não entrega posição utilizável aqui) | Impossível exato nesta API |

## Limites honestos

- **Bloco duplo:** a rota é a mesma do Bloco Gelatina v0.3.1 — esconder o
  original da malha (`section_visibility`) no ato de colocar/minerar e
  redesenhar em tamanho exato com tinta do bioma, graça curta menor no
  fim, longe não esconde. Essa rota ainda aguarda o veredito do seu
  telefone; o teste 5 acima é o que decide.
- **Bloco-entidade** (baú, cama, placa...): parado ao colocar/minerar,
  só encolhe/gira ao quebrar. Porta/planta alta/cama/baú duplo animam
  como peça única.
- **Rachadura minerando** pode não acompanhar a cópia animada (a API de
  desenho não tem overlay de rachadura). Se sumir, o Pulse continua
  marcando cada golpe; me conta no teste.
- **Drops/coletar:** o item real nunca é movido nem escondido — só poeira
  discreta marca o saltinho/pouso. Nada de item duplicado visual.
- Tetos: 24 animações, 6 minerações, 12 fantasmas de drop, raio de
  desenho 24 blocos, remontagens de seção coalescidas com teto/s.

## Coexistência

Desligue/desmarque **Bloco Gelatina** (mesmos momentos animados) e, se
quiser o efeito puro, **Boa Colocação** e **Poeira de Obra** (partículas
no mesmo instante). Com os outros mods (Replay Vivo, Lembrança, Reprise,
Camada a Camada, Zoom, Resolução Viva, shaders) não há colisão de item,
tecla ou tela. Para gravar construção com Camada a Camada/Replay, desligue
o Saltitantes se não quiser cada bloco girando no vídeo.

## Validação local (não é o veredito do telefone)

- `cargo test`: 9/9 (curvas Twirl/Pop/Drop assentam exatas em escala 1.0,
  Pulse/Shake/Wobble, Burst/Twirl, presets/intensidade/calm, tetos,
  remontagem coalescida).
- `cargo sunrise-mod check`: ok — 350 itens de API (Gelatina: 403).
- `cargo sunrise-mod build`: ok, `.smod` de 37 KB; `uses.json` sem
  spyglass nem item registrado. `lib.rs` com 2.203 linhas (~79 KB).
- **Risco de Compile:** moderado-baixo — superfície de API menor que a do
  Gelatina que já compilou no seu telefone, mas é um mod novo e grande.
  **Primeiro corte** se o Compile não terminar: o fantasma de drops
  (`item_spawn`) e os efeitos ao colocar; o núcleo Twirl/minerar/quebrar
  fica.


## v0.1.1 — bloco parado removido (2026-12-25)

O Artur aprovou o giro no vídeo, mas o bloco parado aparecia junto da
cópia girando. Causa: esconder o original dependia de uma remontagem de
seção pedida com espera (coalescer 60 ms + intervalo 90 ms) depois da
colocação — com o giro durando ~420 ms, ela chegava tarde ou a
remontagem do próprio jogo nascia antes do hook, e o bloco rígido
ficava visível durante o giro inteiro.

Correção:
- A célula de **ar mirada** (bloco na mira + face) fica pré-escondida:
  ao colocar, a remontagem do jogo já nasce sem o bloco parado e só a
  cópia girando aparece, sem depender da ordem dos hooks. Só ar —
  planta/água na célula não some antes da hora.
- Esconder virou **prioridade imediata** ao colocar e ao minerar (sem
  espera de coalescer, sem intervalo, sem teto), como reserva para
  colocação rápida fora da mira do tick anterior.
- Restaurar continua prioritário, com a cópia uma graça curta um fio
  menor (0,999) assentada: sem piscar e sem buraco no fim.
- Bloco-entidade (baú, cama) continua parado ao colocar/minerar: ele
  desenha por cima de qualquer esconder de malha.

Teste: remover/desmarcar a 0.1.0, importar só a 0.1.1 (Gelatina
desmarcado), um Compile, Restart now, Resolução Viva em Nativo.
Repetir a cena do vídeo colocando madeira de abeto: um bloco só,
girando e assentando, sem o parado atrás. Depois minerar e quebrar
conferindo um bloco só, com e sem shader.

## v0.1.2 — sem sombra, cor constante, queda suave (2026-12-25)

No vídeo do Artur a cópia girando/caindo escurecia ("faz uma sombra") e
a cor mudava até assentar. Causa: a luz da cópia era amostrada **dentro
da célula do bloco já colocado** — com o bloco opaco lá, a luz guardada
ali é baixa, enquanto o bloco assentado é iluminado pela luz das células
ao redor. Ao assentar, a cor saltava para a clara.

Correção:
- A luz da cópia (colocar, minerar, quebrar e lascas) é o **maior valor
  entre a célula e as seis vizinhas**, por canal — a mesma luz que o
  bloco final recebe. Cor constante do começo ao fim, sem escurecer ao
  girar/cair e sem salto ao assentar, de dia, em caverna com tocha ou
  com shader.
- **Queda mais suave:** o hit-stop virou uma curva contínua (sem o
  solavanco de velocidade no meio) e o estilo Drop pousa com um único
  amasso-rebote amortecido, altura/escala/centro contínuos no contato.
  Twirl padrão, bloco único (pré-esconder a célula) e configurações
  intactos; intensidade continua valendo.

Validações locais: `cargo test --lib` 11/11 (novos: luz dos vizinhos,
hit-stop monotônico sem tranco, Drop contínuo no contato);
`cargo sunrise-mod check` ok — 358 itens de API, os mesmos da 0.1.1 já
compilada no celular; build ok; `uses.json` sem spyglass/item. Não
testado no celular — o Compile decide. Primeiro corte se não terminar:
fantasma de drops e efeitos ao colocar, mantendo esta correção.

Teste: remover/desmarcar a 0.1.1, importar só a 0.1.2 (Gelatina
desmarcado), um Compile, Restart now, Resolução Viva em Nativo.
Repetir a cena do vídeo colocando areia voando em criativo: um bloco só
girando, **mesma cor do começo ao fim**, queda e assentada suaves.
Depois minerar/quebrar e repetir com shader.
