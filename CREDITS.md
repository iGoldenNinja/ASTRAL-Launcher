# ASTRAL source acknowledgments

ASTRAL is a fork of [VODKA 0.7.0](https://github.com/skuza-oss/vodka/releases/tag/v0.7.0)
by skuza and contributors. The engine and launcher retain the upstream GNU
General Public License. The engine workspace specifies GPL-3.0-or-later.
See LICENSE, engine/README.md, engine/LICENSE and launcher/LICENSE.

## F10 settings menu

The layout, input hints, help and drawing code in
engine/crates/larp-hle/src/settings/menu/look.rs adapt the LarpCity v1.3.1
settings painter. The blend pass in engine/crates/larp-gpu/src/overlay/blend.rs
comes from LarpCity 1.2.3 and is also present in v1.3.1. ASTRAL integrates the
painter with its own settings, controls and rendering path.

[LarpCity v1.3.1](https://github.com/larpcity/larp/tree/01a5913403c77f5f86823079791e963f92998daf)
declares GPL-3.0-or-later. The upstream license, contributor acknowledgments
and reference copies of settings/look.rs and overlay.rs are included in
licenses/LarpCity-1.3.1. The reference sources are for comparison and attribution.

## Additional notices

The original third-party licenses, authors and notices accompany their code,
including libdeflate, Opus, D3D12 Memory Allocator and VI-Ultrawide.
Font license files are in launcher/source/src/fonts.
