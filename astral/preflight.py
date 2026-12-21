"""Offline checks for the native runtime and its local, CPU-specific Mesa build."""
from pathlib import Path
import shutil
from .core import read_bytes, parse_json, Problem

# The bundled native engine owns the actual dependency build. This list is for the
# reviewed Ubuntu baseline. Only show a command to the user, never execute it.
UBUNTU = "sudo apt install git python3-venv gcc g++ pkg-config ninja-build glslang-tools make flex bison libxcb1-dev libxcb-randr0-dev libx11-xcb-dev libxcb-dri3-dev libxcb-present-dev libxcb-shm0-dev libxcb-sync-dev libxshmfence-dev libxcb-xfixes0-dev libxrandr-dev libwayland-dev wayland-protocols libdrm-dev libexpat1-dev libzstd-dev libelf-dev zlib1g-dev libxkbcommon-dev libxcb-keysyms1-dev"
TOOLS = ("git","python3","cc","c++","pkg-config","ninja","glslangValidator","make","flex","bison")
PIN = "fec8830e9c94b1d67f3d8469467d5529fb2978cd dc45ab334ab704d386ff825c082fa015c4c6eb51fb2daba2013c75565b20d052"


def missing():
    return [k for k in TOOLS if not shutil.which(k)]


def radv_ready(paths):
    """A stale manifest or a directory copied from a different machine is not enough."""
    try:
        root = paths.deps/"mesa-inst"
        if paths.radv.resolve() != paths.radv:
            return False
        stamp = parse_json(read_bytes(root/".pengvin.json", 32768))
        if not isinstance(stamp,dict) or stamp.get("pin") != PIN:
            return False
        entry = parse_json(read_bytes(paths.radv, 32768))
        lib = Path(entry["ICD"]["library_path"])
        return (lib.is_absolute() and lib.is_relative_to(root) and lib.name=="libvulkan_radeon.so"
                and lib.resolve() == lib and lib.is_file() and lib.stat().st_size > 0)
    except (ValueError,TypeError,KeyError,RuntimeError,Problem,OSError):
        return False
