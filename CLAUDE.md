# Instruções para IAs neste repositório

- Leia `docs/asset-policy.md` antes de tudo: nada do jogo nem material proprietário entra no repositório.
- Para mexer no **launcher** (visual, preload, perfil por placa, pacote), siga `docs/ADAPTAR-O-LAUNCHER.md`.
  O visual tem um padrão (pílula branca que vira barra de carregamento, cartão escuro de configurações,
  fundo de pôr do sol): mantenha-o.
- O **motor** é o do jaxe desde 02/12 (`crates/jaxe-*`, `apps/jaxe`; créditos em `docs/README-jaxe.md`). As
  nossas mudanças entram nele uma por vez, medidas; a ordem está em `docs/PENDENTES.md`, seção 0. Os
  `docs/architecture.md`, `docs/findings.md` e `docs/bug-journal.md` são do motor anterior: servem de
  consulta, mas os arquivos citados neles mudaram de nome (`victory-*` → `jaxe-*`) ou de lugar.
- Compilar o motor: `scripts\build-nvidia.ps1` (o perfil diag que os scripts esperam). Jogar para testar:
  `scripts\play-nvidia.ps1 -Exe <exe do jogo>`. O launcher `apps/opti-vicity` está fora do workspace até
  ser ligado a este motor.
- Mude uma coisa por vez e meça no mesmo save e trajeto antes de concluir que algo melhorou.
