# Instruções para IAs neste repositório

- Leia `docs/asset-policy.md` antes de tudo: nada do jogo nem material proprietário entra no repositório.
- Para mexer no **launcher** (visual, preload, perfil por placa, pacote), siga `docs/ADAPTAR-O-LAUNCHER.md`.
  O visual tem um padrão (pílula branca que vira barra de carregamento, cartão escuro de configurações,
  fundo de pôr do sol): mantenha-o.
- O **motor** é o do larp desde 05/12 (`crates/larp-*`, `apps/larp`, `shaders/`, `locales/`; créditos em
  `docs/README-larp.md`), no branch `base-larp`. Antes era o do jaxe (branch `base-jaxe`). As nossas mudanças
  entram nele uma por vez, medidas. O larp compila todos os pipelines dentro do jogo (segura o menu e a tela
  de loading), então o launcher não prepara nada antes. Os `docs/architecture.md`, `docs/findings.md` e
  `docs/bug-journal.md` são de motores anteriores: servem de consulta, com outros nomes de arquivo.
- Compilar: `cargo build --release -p opti-vicity` (o launcher com o motor dentro, como a release do larp:
  sem o recurso `diagnostics`, que custa quadros; para depurar, `--profile diag --features diagnostics`).
  O exe precisa ao lado de `D3D12\D3D12Core.dll` 1.620.2 (`scripts\get-d3d12.ps1`) e, para DLSS/FSR, das
  pastas `dlss\` e `fsr\` (as do pacote do larp; nunca vão para o repositório). `larp.exe` sozinho: `-p larp`.
- O motor é o código do larp (main 0890fd3, em 06/12; clone em `repos\larp-git`). Para atualizar, aplique
  como patch o `git diff <antigo> <novo>` de `crates apps/larp shaders locales` (sem `apps/larp/src/main.rs`)
  e o do `main.rs` reescrito para `apps/larp/src/lib.rs` (o nosso tem `pub fn main` e `pub mod nvprofile`);
  ajuste à mão o que for rejeitado e confira com `diff -rq --strip-trailing-cr` contra o clone. As nossas
  mudanças no motor: procure `opti-vicity` nos crates (`LARP_RT=off` em `larp-gpu/src/rt.rs`).
- As variáveis `LARP_*` que o launcher passa têm de ser do formato que o larp lê (ex.: `LARP_UPSCALER_SCALE`
  é só número, 0.33 a 1): um valor fora dele é ignorado em silêncio. Confira no log da sessão a linha
  `settings ... fixed by the environment`.
- Mude uma coisa por vez e meça no mesmo save e trajeto antes de concluir que algo melhorou.
