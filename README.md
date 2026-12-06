# opti-vicity

Roda o seu próprio dump de Xbox Series do jogo no PC com Windows, num exe só.
*Runs your own Xbox Series dump of the game on a Windows PC, from a single exe.*

**[Baixe o `opti-vicity.exe` na release mais recente](https://github.com/FlaMeCr0Wn/project-opti/releases/latest)**,
coloque numa pasta própria e abra. O botão **Leia-me** dentro dele tem o resumo.

> Este repositório não tem nada do jogo. Você precisa do seu próprio dump.
> Sem vínculo com a desenvolvedora ou a distribuidora do jogo.

## Como funciona

- A release é só o `opti-vicity.exe`: launcher e motor no mesmo arquivo.
- No primeiro Jogar, o launcher baixa ao lado dele, conferindo tamanho e SHA-256:
  - `D3D12\`: o Direct3D 12 (Agility SDK 1.620.2) do NuGet da Microsoft;
  - `shader-replace\`: os shaders compilados do motor, de uma release própria deste repositório;
  - numa placa AMD, `amd\` no lugar: o motor da versão AMD do larp, com os shaders dele (`engine-amd.zip`).
- DLSS (NVIDIA) e FSR (AMD) vêm dos GitHub da NVIDIA e da AMD, pelos botões do launcher.
- O motor compila os pipelines no menu e na tela de loading do jogo: demora na primeira vez, depois é rápido.
- Ao abrir, o launcher procura nas releases daqui uma versão mais nova; "Atualizar agora" baixa, confere e troca
  o exe (configurações e save ficam).

## Requisitos

Windows 11, placa com DirectX 12 e ray tracing, 32 GB de RAM recomendado.

## Compilar

Rust e as ferramentas de C++ do Visual Studio 2022 com o Windows SDK:

```powershell
cargo build --release --locked -p opti-vicity
```

O resultado é `target\release\opti-vicity.exe`. Para uma release: `scripts\build-launcher.ps1 -Package -AmdTree <checkout do engine-amd>`
(o exe, o `engine-nvidia.zip` e o `engine-amd.zip` em `target\package`; antes, suba a `version` de `apps/opti-vicity/Cargo.toml`).

## Créditos e licença

Motor baseado no larp e no VIctory (Marvisak). GPL-3.0-or-later ([LICENSE](LICENSE)).
Os painéis de desempenho Simples e Completo vêm do nosso overlay anterior, que veio do Neptune (Dolberth, overlay de
zm0kie); o Completo segue o painel de telemetria do Skunk.
