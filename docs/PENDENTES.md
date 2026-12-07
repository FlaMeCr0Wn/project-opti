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
- Do fork do Gimzzy (larp de 05/12 + CNF + Darner; fonte em `repos\GimzzyLarpSrcV3.0.0`, sem git;
  crédito por nome, e ele pede que o nome "GIMZZY" fique no material dele):
  - Fumaça, fogo, clarões de tiro e sangue como retângulos duros: na interpolação de 16 bits
    (`v_interp_p2_f16`) o larp grava sempre a metade de baixo do registrador e ignora op_sel[3], o clamp e
    o omod (`lower.rs`, `low_half`). O Gimzzy corrige em `emit/interphigh.rs` e no `lower.rs`
    (`LARP_INTERP_HIGH_HALF=1`; correção do Darner). Muda a tradução: os pipelines compilam de novo uma vez.
  - `LARP_PATCH_CLZERO` / `LARP_PATCH_WAITS` (`larp-loader/src/console_insn.rs`): troca `clzero` e
    `monitorx`/`mwaitx` no código do jogo na primeira falha, em vez de tratar a exceção toda vez. Só
    ajuda em processador Intel (o Ryzen tem essas instruções); medir.
  - O resto (uns 30 interruptores do CNF ligados por padrão em `apps/larp/src/defaults.rs`) não foi
    medido nem por ele; só um por vez, se uma run mostrar a causa que algum deles trata.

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
