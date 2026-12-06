# Como adaptar o launcher (guia para IAs e pessoas)

Para quem (pessoa ou IA) vai mexer no launcher do opti vicity (`apps/opti-vicity`). Leia antes de mudar.

> Regra nº 1 ([asset-policy.md](asset-policy.md)): **nada do jogo nem material proprietário vai para o
> repositório** (a exceção aprovada é `shaders/replace`, ver a política).

## 1. Mapa do launcher

| Arquivo | O que faz |
|---|---|
| `src/main.rs` | Roda o motor quando recebe argumentos dele; senão abre a página (WebView2). Uma instância só. |
| `ui/index.html` | **A página inteira**: visual, textos PT/EN e a lógica da tela (JS). Vai embutida no `.exe`. |
| `src/web.rs` | Ponte Rust ⇄ página: monta o HTML, manda o estado (`send_state`), recebe os cliques (`on_page`). |
| `src/work.rs` | Fora da janela: baixa os arquivos do motor (D3D12, shaders, DLSS, FSR), roda o jogo, lê o crash. |
| `src/settings.rs` | `launcher.ini`, pastas, e **`environment()`: as chaves `LARP_*` com que o motor roda**. |
| `src/ram.rs`, `saves.rs`, `crash.rs`, `diag.rs`, `drivercache.rs` | RAM, saves, aviso de crash, modo diagnóstico, cache do driver. |

Um clique em **Jogar**: página → `on_page("play")` → `go()` → `work::start()` → baixa o que faltar
(`ensure_engine_files`) → `run()` → o jogo fecha → a página volta.

## 2. O visual (padrão do launcher)

O padrão vem dos frames de design do launcher original. **Mantenha-o** em qualquer tela nova:

- **Fundo**: um **vídeo em loop** (`background-video.mp4`/`.webm` ao lado do `.exe` ou em
  `%LOCALAPPDATA%\opti-vicity`), mudo, cobrindo a janela; ele é servido pelo próprio WebView2 a partir
  da pasta dele (`SetVirtualHostNameToFolderMapping`, host `opti.assets`, em `web.rs`), porque não cabe
  na página. **Pausa enquanto o jogo roda ou a janela está escondida** (não gasta GPU durante o jogo).
  Sem arquivo local, o vídeo vem do release `arte` do GitHub do projeto (`VIDEO_URL` em `web.rs`;
  não é empacotado). Sem conexão, a imagem `background.png/.jpg/.webp` (≤ 1,4 MB) respirando devagar; sem nenhuma, um
  degradê de entardecer. A página inteira (`NavigateToString`) tem limite de 2 MB: imagem de fundo e
  título entram como data URI, por isso o título deve ter ≤ 400 KB e, com vídeo, a imagem de fundo
  nem entra. Vídeo testado: H.264 4K, 36 s, sem áudio, `moov` no início (`-movflags +faststart`).
  **O fundo fica parado** (só o vídeo tocando): nada mexe nele quadro a quadro. Seguir o mouse,
  partículas, brilho com mesclagem e desfoque por cima de um vídeo 4K deixavam a janela travando.
- **Topo**: marca `V/` + "OPTI VICITY" à esquerda; ícones redondos e transparentes à direita
  (controles, save, logs, **engrenagem** = configurações). Bolinha amarela pulsando = algo pede atenção.
- **Janela sem barra de título, cantos arredondados, tamanho fixo** (`web.rs`: `WM_NCCALCSIZE`,
  `DWMWA_WINDOW_CORNER_PREFERENCE`, estilo `FIXED` sem moldura de redimensionar nem maximizar): depois
  da engrenagem, um traço fino e minimizar / fechar no mesmo estilo (o fechar esquenta para o rosa do
  logo). O fundo vazio arrasta a janela (`win|drag`). **Cuidado com nomes de classe curtos**: `.x`,
  `.sw` etc. já existem; duas colisões assim já quebraram o seletor S/X e as bordas.
- **Canto inferior direito**: HUD do PC sem caixa (placa, CPU, RAM) com um anel fino do uso de RAM
  ("38% RAM"); com pouca RAM fica âmbar e o que fechar vai só no tooltip.
- **Centro**: a arte do título (`title.png/.webp/.jpg` ao lado do `.exe`, até 400 KB), entrando com
  um "rise" e flutuando; sem arquivo, o logo SVG do opti vicity.
- **Embaixo**: **uma pílula branca "Jogar"** (Poppins 600, texto escuro). Enquanto baixa os arquivos do
  motor, **o próprio botão se transforma na pílula de carregamento** (as proporções do launcher antigo: 116×34 → 300×24
  numa janela de 800×450). **O progresso é uma onda, como as barras do Windows**: uma faixa suave de
  cor atravessa a pílula branca da esquerda para a direita, sem parar, e atrás dela a pílula volta a
  ficar branca. A cor da faixa é a do ponto onde ela está no **degradê do logo do GTA VI**: laranja ao
  entrar (esquerda), depois coral, rosa, roxo e **azul ao sair** (direita). É um degradê fixo na
  pílula visto por uma máscara suave que se move (`.prog .wave`, `@keyframes wave`): só a máscara
  anda, e o custo é baixo. **Dentro da pílula, só a porcentagem**, em preto. A fase, a etapa, a
  contagem e o tempo restante ficam na linha de baixo. Já foram rejeitados: barra que enche, contorno
  que se desenha, brilho/glow e animação em blocos.
- Uma linha de texto discreta sob a pílula (estado, teclas do jogo).
- **Configurações**: cartão escuro (`--card #2a2833`), cantos 26 px, marca à esquerda, título
  centralizado, X à direita; abas à esquerda; linhas com rótulo e controle; toggles com gradiente;
  o fundo desfoca atrás. Diálogos usam o mesmo cartão, menor.
- Animações: curvas `--ease` e `--spring` (topo do CSS); respeite `prefers-reduced-motion`.
- Fontes: Poppins (Google Fonts, com fallback Segoe UI). Cores todas em `:root`.

Para ver a página sem compilar: abra `ui/index.html` no navegador. Fora do launcher ela entra num **modo demo** com um PC inventado. Atalhos na URL:
`#first` (arquivos do motor ainda não baixados), `#run` (um Jogar acelerado), `#settings`, `#settings-sh`
(aba Shaders), `#controls`, `#about`, `#leftovers`. Para ver o fundo e o título, troque `{{BG}}`/`{{TITLE}}` numa cópia.

Toda mensagem nova do Rust para a página passa por `send()` em `web.rs`; o JS trata em `onMessage()`.
Campos novos de estado entram em `send_state()` (Rust) e em `render()` (JS), e também no `demo()`.

- **Ícone do app** (barra de tarefas, Explorer, atalhos): `apps/opti-vicity/assets/icon.ico`, a marca
  "V/" do opti vicity em branco sobre transparente, em 16–256 px. O `build.rs` usa esse arquivo quando
  ele existe; sem ele, desenha o emblema antigo. Para trocar, gere outro `.ico` com esses tamanhos
  (ex.: Pillow, `img.save('icon.ico', sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])`).
  O Explorer guarda ícones em cache: um exe recompilado no mesmo lugar pode mostrar o ícone velho até
  o cache se atualizar.


## 3. As opções e o motor

Cada opção vira uma chave `LARP_*` em `settings::environment()`. **O formato tem de ser o que o larp lê**
(`crates/larp-hle/src/settings.rs` e as `Setting` de `crates/larp-game/src/settings.rs`): um valor fora
dele é ignorado em silêncio. Depois de mudar, confira no `game.log` a linha `settings ... fixed by the
environment`. Chaves herdadas do sistema não chegam ao motor; para testar uma, use
`%LOCALAPPDATA%\opti-vicity\test-env.txt` (`LARP_NOME=valor`, uma por linha).

Uma opção nova: o campo em `Config` (com `load`, `choose` e `save`), a chave em `environment()`, o campo no
`send_state()` (web.rs), a linha no HTML (`data-set="nome"`) e o valor no `demo()` da página.

## 4. O que fica ao lado do exe

O launcher baixa, conferindo tamanho e SHA-256 (`work.rs`):

| Pasta | De onde |
|---|---|
| `D3D12\` | Agility SDK do NuGet da Microsoft (`D3D12_VERSION`). |
| `shader-replace\` | Em placa NVIDIA (e as outras que não são AMD): `engine-nvidia.zip` da release deste repositório (tag, tamanho e hash em `engine-nvidia.txt`). |
| `amd\` | Só em placa AMD: `engine-amd.zip` da mesma release (`engine-amd.txt`): `opti-vicity-amd.exe`, os shaders dele e uma cópia do `D3D12\`. |
| `dlss\` | GitHub da NVIDIA (`DLSS_TAG`), pelo botão. |
| `fidelityfx\` | GitHub da AMD (`FIDELITYFX_TAG`), pelo botão. |

Cada pasta baixada de uma release guarda a tag num `.release`: um launcher que cita outra tag baixa de novo.
`OPTI_ENGINE=amd` ou `nvidia` no ambiente do launcher força um dos motores (teste).

Opcionais, da pessoa: `background-video.mp4`, `background.png`, `title.png`.

## 5. Release

`scripts\build-launcher.ps1 -Package -AmdTree <checkout do base-larp-amd>` compila sem caminhos deste PC, gera
`target\package\engine-nvidia.zip` e `engine-amd.zip`, grava `engine-nvidia.txt` e `engine-amd.txt` e compila de novo.
Publique primeiro a release dos dois zips (com a tag dos arquivos, sem marcar como "Latest"), depois a do
`opti-vicity.exe`.

Atualizações (`update.rs`): ao abrir, o launcher lê as releases pela API do GitHub e oferece a mais nova com
tag `v<versão>` (ou `v<versão>-<commit>`), nem rascunho nem pré-release, que tenha um `opti-vicity.exe` maior
que a sua `version` (`apps/opti-vicity/Cargo.toml`). Baixa ao lado, confere tamanho e SHA-256 que o GitHub
dá (`digest`), renomeia o exe atual para `.old`, põe o novo no lugar e o abre com `--updated` (que espera o
antigo fechar e apaga o `.old`). Por isso: **suba a `version` a cada release**, e uma release de teste vai
como pré-release.

## 6. Problemas comuns

| Sintoma | Onde olhar | Causa provável |
|---|---|---|
| O jogo fecha com erro | `game.log` e o aviso do launcher (`crash.rs`) | Memória, Smart App Control, heap de shaders da NVIDIA (device removed). |
| Falha ao baixar | a linha de estado | Sem internet, ou a release de shaders ainda não publicada. |
| Não oferece a versão nova | a release | Tag sem `v`, pré-release, sem `opti-vicity.exe`, ou `version` igual. |
| Aviso de WebView2 | — | Instale o WebView2 Runtime da Microsoft. |
| SmartScreen avisa | — | O exe não é assinado: "Mais informações" → "Executar assim mesmo". |

## 7. Checklist ao terminar uma mudança

- [ ] `cargo test --release -p opti-vicity` e `cargo xtask policy` passam.
- [ ] A página funciona no modo demo (início, baixando, configurações, controles, diálogos).
- [ ] Testei no launcher de verdade, em PT e EN.
- [ ] Nada do jogo entrou no repositório.
