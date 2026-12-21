# Trainer components

The ASTRAL menu uses original C++ UI, procedural day/night artwork and an original desktop icon. Navigation follows the [Menyoo v3.6.1 controls](https://github.com/joeplenty/menyoo-dx12/tree/v3.6.1#controls). No Menyoo code, assets or binaries are included.

- [ViceHook 0.28.1](https://github.com/0x000NULL/vicehook/releases/tag/v0.28.1) supplies the Windows x64 runtime and the build SDK. Keep [LICENSE](ViceHook/LICENSE) and [NOTICE.md](ViceHook/NOTICE.md) together, including MinHook and the GTA VI NativeDB attribution and change notes under CC BY 4.0. The SDK ships in the developer kit only. The launcher provides its own INI with update checking and hot reload disabled.
- [ACDevkit/Kerosene v0.10.1-alpha](https://github.com/ACDevkit/Kerosene/releases/tag/v0.10.1-alpha) supplies adapted character and temperament definitions, native usage, model identifiers, lookup helpers and the curated equipment and weather lists. See [its MIT license](Kerosene-LICENSE).
- [Maxello1/kerosene-stash-bag](https://github.com/Maxello1/kerosene-stash-bag/tree/b42c6a33862ec29fd633df182429d9eb7421698a) supplies the basis for the inventory adapter with additional build, target, slot and transaction checks. See [its MIT license](Stash-Bag-LICENSE).

Keep this directory with the runtime. ASTRAL is an independent project.

