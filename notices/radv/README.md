# Private RADV for PengVIn

This independent ASTRAL build includes AMD’s open-source Vulkan driver from Mesa 26.3.1 with the PengVIn patch, built for x86-64-v3 on Ubuntu 24.04. It uses libdrm 2.4.133 and an AMD device name table from that version. The Vulkan driver manifest resolves a library in the same folder. The launcher assigns it to the PengVIn process and the local driver check. ASTRAL installs no global Vulkan configuration.

The library uses XCB Keysyms 0.4.0 from the Ubuntu development package and the libdrm fallback as static inputs. The build uses Wayland protocols 1.49. No claim of formal Vulkan conformance is made. The optional local CPU-specific driver is built separately by PengVIn.

- [License texts](LICENSES.txt) and [source attributions](COPYRIGHT.txt) accompany this build. The source kit contains the Mesa snapshot, the PengVIn patch, the libdrm and Wayland protocols source archives and the build script.
- [Mesa revision](https://gitlab.freedesktop.org/mesa/mesa/-/commit/fec8830e9c94b1d67f3d8469467d5529fb2978cd) · [Mesa licensing](https://docs.mesa3d.org/license.html) · [libdrm](https://dri.freedesktop.org/libdrm/) · [Wayland protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) · [XCB util keysyms](https://xcb.freedesktop.org/)
- [PengVIn](https://radicle.network/nodes/oak.radicle.garden/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b) main revision `bd66bedcb0c35edd55cee7e90a3a0a9e207dce47`. The upstream patch is included unmodified. The PengVIn license and additional notices are in the adjacent pengvin directory.
- [Build instructions and hashes](https://github.com/iGoldenNinja/ASTRAL-Launcher/blob/linux-v1.2.2/BUILD.md)
