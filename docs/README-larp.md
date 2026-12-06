# larp (the engine since 2026-12-05)

opti-vicity's engine is larp's (`crates/larp-*`, `apps/larp`, `shaders/`, `locales/`), taken whole
from its Community Enhanced Fork, v1.1.2 (main 6ec5cf2), updated to main 0890fd3 (after v1.1.11) on 2026-12-06, GPL-3.0-or-later. The launcher
(`apps/opti-vicity`) runs it from its own exe.

## Credits

- larp: its original authors, and the Community Enhanced Fork by gamingwithhomie and its contributors.
- Ports into larp from Darner (GPL-3.0-or-later) and community patches, as larp's README lists them.
- larp is a modified version of VIctory, by Marvisak.

The source files were given to the opti-vicity owner for this port. Licensed under GPL-3.0-or-later,
see [LICENSE](../LICENSE).

## What changed from larp's own tree

- `apps/larp` is a library too (`src/lib.rs`), so `opti-vicity.exe` carries the engine; `larp.exe`
  still builds from `src/main.rs`.
- Nothing else of the engine yet: our changes from jaxe's base go in one by one, measured.