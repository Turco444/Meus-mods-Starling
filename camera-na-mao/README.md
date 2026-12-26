# Câmera na Mão v0.1.0 — Starling 0.9.3

Câmera de mão cinematográfica: a câmera se comporta como segurada na mão,
com molas amortecidas e ruído suave de baixa frequência. Reimplementação
**original, com código próprio**, do comportamento público do **Handycam**
(autor **vercim**, LGPL-3.0-only — https://modrinth.com/mod/handycam).
Nada do código ou dos assets do jar foi copiado; só metadados públicos
(nome, autor, licença e a lista de opções). As dependências Java
(cloth-config, fabric-api) não foram portadas — não fazem sentido no
Starling. Só visual, só cliente, funciona em qualquer servidor.

## Efeitos (cada um com liga/desliga + intensidade 0–2, padrão 1)

- **Inclinação frente/trás** ao acelerar/parar (+ leve mergulho correndo)
- **Inclinação lateral** andando de lado (strafe)
- **Respiração parado** e **deriva parado** com tremor fino da mão
- **Balanço ao andar/correr** (balanço extra correndo ajustável)
- **Tranco ao pular** e **impacto ao cair**, proporcional à queda
- **Mergulho ao agachar**
- **Inércia ao virar** a câmera, modo **Adianta (lead)** ou **Atrasa (lag)**
- **Balanço ao comer/beber** (mastigação)
- **Chute ao acertar golpe** e **tremida ao tomar dano**
- **Arco/besta**: inclinação mirando, deriva some com a mira firme
  (concentração) e recuo ao soltar a flecha
- **Onda de explosão próxima** e **tremida de raio próximo**, com
  distância máxima ajustável (detectadas pelo som, com distância)

Gerais: intensidade geral, efeitos em 2ª/3ª pessoa (padrão: só 1ª pessoa,
para não tremer a câmera do Replay Vivo/Lembrança), desligar voando no
criativo, frequência da deriva, tremor fino, reduzir durante o zoom.
Tetos de conforto sempre valem (roll ≤ 4°, pitch ≤ 3,5°, posição ≤ 0,09
bloco), mesmo com tudo no máximo. Desliga suave em menus e com HUD
escondido (F1/cinema).

## Limites honestos (diferenças do original)

- Os padrões numéricos do Handycam não são públicos; os daqui são nossos,
  sutis para celular — ajuste nos sliders se quiser mais/menos.
- **Crosshair drift** (mira derivando) e **crosshair shrink** do arco não
  têm rota na API: fora.
- **Detail layers** e **vanilla FOV** do original: fora (o FOV do jogo já
  é respeitado; a redução no zoom é aproximada pelo FOV estreito e depende
  da ordem dos mods — se o Zoom Cinematográfico aplicar depois, a tremida
  pode não reduzir).
- Comer é detectado pelo item em uso: itens usáveis que não são comida,
  arco, escudo, luneta ou tridente também balançam como comer.
- Durante reprodução do Replay Vivo/Lembrança em 1ª pessoa a tremida pode
  somar à câmera deles (não há como detectar); em 3ª pessoa o padrão já
  não aplica, e HUD limpo desliga.
- Explosão/raio são detectados pelo som: sem som (volume zerado), sem onda.

## Instalação

Options > Mods > importar `camera_na_mao-0.1.0.smod`, deixar marcado,
**Compile** com internet, **Restart now**. Configurações no próprio mod,
em português. Nenhum item registrado, nenhuma tecla — não colide com
Zoom (Z), Replay Vivo, Lembrança nem Iris.

## Teste no celular

1. Parado olhando uma paisagem: respiração e deriva bem sutis.
2. Andar, correr e andar de lado: balanço, inclinação lateral.
3. Virar a câmera rápido para os lados: inércia acompanhando (lead).
4. Pular e cair de uma altura: tranco e impacto proporcional.
5. Agachar, comer algo, acertar um mob, tomar dano de queda/zumbi.
6. Mirar com arco uns segundos e soltar: deriva some, recuo ao soltar.
7. TNT explodindo a uns 10 blocos: onda na câmera.
8. Zerar a intensidade de um efeito (ex.: balanço ao andar) e conferir
   que só ele some; segurar o zoom e conferir a tremida reduzida.
