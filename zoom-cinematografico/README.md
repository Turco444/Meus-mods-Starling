# Zoom Cinematográfico — mod para Starling 0.9.3 (Android)

Zoom estilo **câmera profissional**: segure o botão de zoom e a imagem
aproxima suavemente enquanto as **lâminas da íris fecham** girando (como a
abertura de uma lente de verdade), com **vinheta** nas bordas, **marcas de
foco** no centro e a leitura da ampliação ("4.0x") no rodapé, igual ao visor
de uma câmera. Solte o botão e a lente **abre de volta** com a mesma
suavidade, sem tranco. É só visual e só do cliente — não muda nenhuma regra
do jogo e funciona em qualquer servidor, mesmo sem o mod lá.

## Para qual jogo é

- **Starling 0.9.3 no Android (arm64-v8a)** — o mesmo do Boa Colocação.
- Arquivo `zoom_cinematografico.smod`, formato nativo do motor (Sunrise),
  feito contra o build `814d486` (jogo 26.3), o mesmo pin do Boa Colocação
  0.1.1, com as mesmas correções (autores preenchidos e registro
  idempotente).

## Como instalar no celular

1. Baixe o arquivo **`zoom_cinematografico.smod`** para o celular.
2. Abra o **Starling** e vá em **Options > Mods**.
3. Importe o arquivo (seletor de arquivos da tela de mods) e deixe ele
   marcado.
4. Toque em **Compile** (precisa de internet). Quando aparecer "Your native
   mods are ready", toque em **Restart now**.
5. Depois de reiniciar, confira em **Options > Mods**: o Zoom
   Cinematográfico deve mostrar **Configurações**, sem o aviso amarelo
   "Não compilado".

> ⚠️ Mod nativo roda como parte do jogo, então só instale de fontes em que
> você confia. Este foi feito para você e o código-fonte está no
> `zoom_cinematografico-fonte.zip` para conferir.

## O botão de zoom 📷

O mod registra uma tecla própria: **Z** (dá para trocar em
**Options > Controls**, na seção do mod, "Zoom cinematográfico (segurar)").

No celular, o jeito de ter um **botão específico na tela** é criar um botão
de toque personalizado do próprio Starling segurando essa tecla:

1. Abra o **editor de controles de toque** (segure o botão de pausa por
   cerca de 1 segundo, ou pelas configurações de toque).
2. Adicione um **botão personalizado** novo.
3. Na ação dele, escolha **tecla do teclado** e selecione **Z**.
4. Se quiser, escolha o ícone **Zoom** (a lupinha) e arraste o botão para
   onde ficar confortável para o seu dedo (perto dos botões de ação costuma
   funcionar bem).
5. Salve o layout. Pronto: **segurar esse botão = zoom**, soltar = a lente
   abre de volta.

Com teclado ou controle conectados, é só segurar a tecla **Z** (ou a que
você configurar).

> Por que não vem um botão pronto do mod? A API de mods do Starling 0.9.3
> não permite que um mod crie botão de toque próprio — só tecla configurável.
> O botão personalizado acima é o mecanismo oficial do Starling para isso, e
> ele segura a tecla Z enquanto seu dedo estiver nele, então o efeito é o
> mesmo. Se um dia você trocar a tecla do zoom em Options > Controls,
> troque também a tecla do botão personalizado para combinarem.

## Configurações

Nas configurações do mod (tela de mods):

- **Força do zoom** — 2x a 8x (padrão 4x).
- **Velocidade da transição** — 0,5x a 2x (padrão 1x, cerca de 0,45s para
  fechar ou abrir; 0,5x é mais lento e cinematográfico).
- **Animação da lente (íris)** — liga/desliga as lâminas e as marcas de foco.
- **Vinheta cinematográfica** — liga/desliga o escurecimento das bordas.
- **Alternar em vez de segurar** — um toque liga o zoom, outro desliga
  (bom para gravar vídeo sem ficar segurando o botão).

Dica para gravar: com o HUD escondido (F1), a lente e as marcas somem e
fica só o zoom limpo.

## Limitações (seja nosso testador 🙏)

- **Não foi testado dentro do jogo nem no seu celular.** Passou na
  verificação oficial (`cargo sunrise-mod check`), nos 4 testes unitários e
  o build local gerou o `.smod`, mas o teste de verdade é o seu Compile no
  celular. Se ficar "Não compilado", me manda print da mensagem final do
  Compile e um ZIP novo de **Options > Diagnostics** logo depois da
  tentativa, igual ao Boa Colocação.
- O zoom também funciona junto com a luneta (spyglass), somando os dois.
- Se o Boa Colocação 0.1.1 ainda estiver pendente de teste, pode importar
  os dois e compilar tudo de uma vez.

## Arquivos

- `zoom_cinematografico.smod` — o mod para importar no Starling (SHA-256:
  `52d0ab3ad6d2e6e21477b7e5b80623f9c1d37145309d965f6abda429f60e3846`).
- `zoom_cinematografico-fonte.zip` — código-fonte completo (Rust, licença MIT).
