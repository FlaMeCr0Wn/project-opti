# Pendentes

O que falta no opti-vicity, para não se perder entre as sessões. Ao terminar um item, tire-o daqui
(o commit registra). Regra de sempre: mude uma coisa por vez e meça no mesmo save e trajeto.

PC de medida: Ryzen 7 5800X3D, RTX 3080 Ti 12 GB, 32 GB de RAM, saída 4K.

## 1. Testar no jogo

- Cada opção do launcher chega ao motor: conferir no `game.log` a linha
  `settings ... fixed by the environment` (upscaler, modo, geração de quadros, Reflex, janela,
  limite de fps, botões na tela, painel, texturas, mouse, ray tracing desligado).
- O primeiro Jogar numa pasta limpa: o download do Direct3D 12 e dos shaders (depois da release de shaders).
- A atualização pelo launcher: publicar uma versão maior e ver o aviso, o download e a troca do exe.
- Heap de shaders da NVIDIA em 2048 MB (pede administrador): o fim do "device removed".
- Ray tracing desligado (`LARP_RT=off`, nossa única mudança no motor): quanto de fps ganha.

## 2. Travadas e desempenho

- Travadas ao explorar o mapa: o `game.log` do larp anota cada espera de pipeline de 250 ms ou mais;
  achar a causa antes de mexer.
- Portar, uma por vez e medidas, as nossas ideias de streaming e cópias que fizerem sentido no larp.

## 3. Launcher

- Trocar o prefixo `LARP_` das chaves por `OPTI_` com um script que se possa rodar de novo a cada
  atualização do larp.
- O nosso painel e a legenda da janela, se o painel do larp não bastar.
- Voltar para uma versão anterior (rollback): uma lista de versões (Leia-me ou Configurações) com
  "Instalar esta", usando o `update::apply` que já existe. Só versões 2.0.0 ou mais novas (as 1.x não
  têm atualizador e prenderiam a pessoa nelas); guardar a versão escolhida para o ponto vermelho não
  voltar até sair uma mais nova. Cada exe baixa a release `engine-<data>` que ele cita: nunca apagar as
  antigas do GitHub. Testar só depois de duas releases 2.x publicadas.

## 4. Release

- Publicadas em 2026-12-06: `engine-2026-12-06` (`engine-nvidia.zip`, `engine-amd.zip`) e `v2.0.0-7a11311`.
  A cada versão: subir a `version`, `scripts\build-launcher.ps1 -Package -AmdTree ...`, a release `engine-<data>`
  sem "Latest" e depois a do `opti-vicity.exe`.

## 5. AMD

- Feito: o ramo `engine-amd` (o `amd-test` do larp) e o launcher baixando o `engine-amd.zip` numa placa AMD.
- Testar numa placa AMD de verdade: o download do `amd\`, o jogo abrindo e o fps.
- A cada atualização do larp: mesclar o `main` e o `amd-test` de novo no clone e reaplicar nos dois ramos.

## 6. Planos grandes

- Launcher e motor num só download (já é assim: falta a release).
- Nomes próprios em tudo (crates, chaves, textos), os outros projetos só como crédito.
- Rever cada área pela documentação do SDK, não por contornos.
