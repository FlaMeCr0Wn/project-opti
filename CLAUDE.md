# Instruções para IAs neste repositório

- Leia `docs/asset-policy.md` antes de tudo: nada do jogo nem material proprietário entra no repositório.
- Para mexer no **launcher** (`apps/opti-vicity`), siga `docs/ADAPTAR-O-LAUNCHER.md`. O visual tem um padrão
  (pílula branca que vira barra de carregamento, cartão escuro de configurações, fundo de pôr do sol): mantenha-o.
- O **motor** é o do larp (`crates/larp-*`, `apps/larp`, `shaders/`, `locales/`; créditos em `docs/README-larp.md`).
  Ele compila os pipelines dentro do jogo, então o launcher não prepara nada antes. As nossas mudanças entram uma
  por vez, medidas; hoje `LARP_RT=off` em `larp-gpu/src/rt.rs` e, no build para outros (`--cfg opti_share`),
  `larp-core/src/policy.rs` sem a pasta onde foi compilado.
- Compilar: `cargo build --release -p opti-vicity` (launcher com o motor dentro; sem `diagnostics`, que custa
  quadros). Release: suba a `version` de `apps/opti-vicity/Cargo.toml` (os launchers instalados se
  atualizam pela tag `v<versão>`) e rode `scripts\build-launcher.ps1 -Package -AmdTree <checkout do engine-amd>`.
  O launcher baixa ao lado do exe `D3D12\`, `shader-replace\` (ou `amd\` numa placa AMD), `dlss\` e `fidelityfx\`;
  nada disso vai para o repositório.
- **AMD**: o larp mantém a AMD num ramo próprio (`amd-test`). O nosso é o ramo `engine-amd` = `engine-nvidia` mais o
  diff do `amd-test` mesclado no `main` do larp (só `crates apps/larp shaders locales`). Dele sai o `larp.exe` que vai
  como `opti-vicity-amd.exe` no `engine-amd.zip`; numa placa AMD o launcher roda esse (`settings::amd_engine`).
  Mudança no launcher: faça no `engine-nvidia` e mescle no `engine-amd`.
- Motor no larp `main` 54c5a3d (v1.2.3 e mais; mimalloc no `apps/larp/src/lib.rs`, alocador dos dois exes), sem o idioma russo (`ru.json`, fora a pedido); AMD na tag `v1.2.3-amd.2` (dfb8574; o larp publica a AMD em tags que o `amd-test` não acompanha) mesclada nele (clone em `repos\larp-git`, ramo `opti-amd`). Para atualizar, aplique como patch o
  `git diff <antigo> <novo>` de `crates apps/larp shaders locales` (sem `apps/larp/src/main.rs`) e o do `main.rs`
  reescrito para `apps/larp/src/lib.rs`; ajuste à mão o que for rejeitado e confira com
  `diff -rq --strip-trailing-cr` contra o clone.
- As chaves `LARP_*` que o launcher passa têm de estar no formato que o larp lê (ex.: `LARP_UPSCALER_SCALE` é só
  número, 0.33 a 1): um valor fora dele é ignorado em silêncio. Confira no log a linha
  `settings ... fixed by the environment`.
- Mude uma coisa por vez e meça no mesmo save e trajeto antes de concluir que algo melhorou.
