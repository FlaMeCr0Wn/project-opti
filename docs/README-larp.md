# O motor (larp)

O motor do opti-vicity é o do larp (`crates/larp-*`, `apps/larp`, `shaders/`, `locales/`), do Community
Enhanced Fork, atualizado até o `main` indicado no `CLAUDE.md`. GPL-3.0-or-later.

## Créditos

- larp: seus autores originais e o Community Enhanced Fork (gamingwithhomie e colaboradores), com as
  portas e correções da comunidade que o README do larp lista.
- O larp é uma versão modificada do VIctory, de Marvisak.

## O que muda em relação ao larp

- `apps/larp` também é biblioteca (`src/lib.rs`), para o `opti-vicity.exe` levar o motor dentro;
  `larp.exe` continua compilando de `src/main.rs`.
- `LARP_RT=off` em `crates/larp-gpu/src/rt.rs`: desliga o ray tracing (a opção do launcher).
- `--cfg opti_share` em `crates/larp-core/src/policy.rs`: o build para outros não guarda no exe a pasta onde
  foi compilado (a checagem pelo `.larp-root` continua).
- Placas AMD: o ramo `base-larp-amd` leva as mudanças do ramo `amd-test` do larp; o launcher baixa esse motor
  só numa placa AMD.
