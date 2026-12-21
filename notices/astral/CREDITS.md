# ASTRAL source acknowledgments

ASTRAL is a fork of [VODKA 0.8.0](https://github.com/skuza-oss/vodka/releases/tag/v0.8.0)
by skuza and contributors. The engine and launcher retain the upstream GNU
General Public License. The engine workspace specifies GPL-3.0-or-later.
See LICENSE, engine/README.md, engine/LICENSE and launcher/LICENSE.

## Engine and launcher

The runtime follows the [0.8.0 engine source](https://github.com/skuza-oss/vodka/tree/7fc1ea06e380a0159d895c24743615d24f23bcdc).
The replacement shaders and associated licenses come from that release's
Windows package. ASTRAL adds its NVIDIA indirect pipeline guard, leaves the
driver profile unchanged and applies ASTRAL styling to the 0.8.0 F10 overlay.
This release builds on ASTRAL 1.2.0 and adds a Wide F9 panel.

## Optional ASTRAL Trainer

The optional story menu uses ViceHook 0.28.1, adapted Kerosene definitions and the Kerosene Stash Bag adapter. The [component credits](trainer/payload/notices/CREDITS.md) in the source tree describe the work and its licenses. In the Windows ZIP see trainer/notices/CREDITS.md and the adjacent notices. The menu is off by default.

## LarpCity attribution

Previous ASTRAL settings work used the LarpCity v1.3.1 menu and overlay.
This release uses the 0.8.0 overlay implementation in
engine/crates/larp-overlay. The historical reference sources and notices
remain available under licenses/LarpCity-1.3.1.

[LarpCity v1.3.1](https://github.com/larpcity/larp/tree/01a5913403c77f5f86823079791e963f92998daf)
declares GPL-3.0-or-later. The upstream license, contributor acknowledgments
and reference copies of settings/look.rs and overlay.rs are included in
licenses/LarpCity-1.3.1. The reference sources are for comparison and attribution.

## Additional notices

The original third-party licenses, authors and notices accompany their code,
including libdeflate, Opus, D3D12 Memory Allocator and VI-Ultrawide.
Font license files are in launcher/source/src/fonts.
