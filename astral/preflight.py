"""Linux volume checks and PengVIn driver selection. No system installer or global ICD."""
from pathlib import Path
import os
import re
import shutil
import subprocess
import sys
from . import payload
from .core import read_bytes, parse_json, Problem, write_json, require, output_path

# The native engine can optionally build a tuned driver on this PC. Display only.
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


DRIVER = "payload/radv/libvulkan_radeon.so"
MANIFEST = "payload/radv/radeon_icd.x86_64.json"
RUNTIME = {"libelf.so.1":"libelf1t64", "libxcb-dri3.so.0":"libxcb-dri3-0",
           "libwayland-client.so.0":"libwayland-client0", "libz.so.1":"zlib1g",
           "libzstd.so.1":"libzstd1", "libxcb.so.1":"libxcb1", "libX11-xcb.so.1":"libx11-xcb1",
           "libxcb-present.so.0":"libxcb-present0", "libxcb-xfixes.so.0":"libxcb-xfixes0",
           "libxcb-sync.so.1":"libxcb-sync1", "libxcb-randr.so.0":"libxcb-randr0",
           "libxcb-shm.so.0":"libxcb-shm0", "libxshmfence.so.1":"libxshmfence1",
           "libexpat.so.1":"libexpat1", "libstdc++.so.6":"libstdc++6", "libgcc_s.so.1":"libgcc-s1"}


def build_packages():
    """Use the distribution inventory only on request in the advanced build panel."""
    packages = UBUNTU.split()[3:]
    query = shutil.which("dpkg-query")
    if not query:
        return None
    try:
        report = subprocess.run([query, "-W", "-f=${Package} ${db:Status-Status}\\n", *packages],
                                capture_output=True, text=True, timeout=6,
                                env={**os.environ, "LC_ALL":"C"})
        if report.returncode not in (0, 1):
            return None
        installed = {line.split()[0] for line in report.stdout.splitlines() if line.endswith(" installed")}
        return [key for key in packages if key not in installed]
    except (OSError, subprocess.SubprocessError):
        return None


def use_local(paths):
    """Keep a working prior build. An explicit choice survives updates outside settings.json."""
    if not radv_ready(paths):
        return False
    choice = paths.config / "radv-choice.json"
    try:
        return not choice.exists() or parse_json(read_bytes(choice, 128)) == {"driver":"local"}
    except (OSError, Problem):
        return False


def choose_local(paths, enabled):
    require(not enabled or radv_ready(paths), "No complete local RADV build is available.")
    write_json(paths.config/"radv-choice.json", {"driver":"local" if enabled else "bundled"})


def driver_name(paths):
    return "Local RADV build" if use_local(paths) else "Bundled RADV"


def driver_manifest(paths):
    if use_local(paths):
        return paths.radv
    try:
        lib = payload.verified(DRIVER)
        payload.verified("payload/radv/amdgpu.ids")
        manifest = payload.verified(MANIFEST)
        require(lib.parent == manifest.parent, "Unexpected driver location.")
        return output_path(manifest)
    except (OSError, Problem) as exc:
        raise Problem("Bundled RADV is missing or changed. Reinstall the verified Linux package.") from exc


def check_library():
    """Report missing desktop libraries in a child process without touching global drivers."""
    lib = payload.verified(DRIVER)
    command = [sys.executable, "-I", "-B", "-c",
               "import ctypes,sys; ctypes.CDLL(sys.argv[1]).vk_icdGetInstanceProcAddr", str(lib)]
    try:
        p = subprocess.run(command, env={"PATH":"/usr/bin:/bin", "LC_ALL":"C"},
                           capture_output=True, timeout=12)
    except (OSError, subprocess.SubprocessError) as exc:
        raise Problem("Could not check the bundled AMD driver. Check the Linux installation.") from exc
    if p.returncode:
        err = p.stderr.decode(errors="replace")
        match = re.search(r"(?m)^OSError: ([A-Za-z0-9_.+-]+\.so(?:\.\d+)*):", err)
        if match:
            soname = match[1]
            package = RUNTIME.get(soname)
            hint = " On Ubuntu 24.04 or Mint 22, install "+package+"." if package else ""
            raise Problem("Bundled RADV needs "+soname+"."+hint+" Then check setup again.")
        raise Problem("Bundled RADV could not load. Check your x86-64-v3 CPU, runtime libraries and executable filesystem. Try the Ubuntu package.")


def game_notice(folder):
    if not folder:
        return ""
    try:
        flags = os.statvfs(folder).f_flag
    except OSError:
        return ""
    ro = bool(flags & os.ST_RDONLY)
    nx = bool(flags & getattr(os, "ST_NOEXEC", 8))
    if not (nx or ro):
        return ""
    options = "read-only and noexec" if ro and nx else "noexec" if nx else "read-only"
    return ("Game drive is "+options+". Reading files can still work. If the engine reports a permission error, "
            "try a separate copy on an executable Linux drive. Keep the original intact.")


def data_issue(paths):
    root = paths.data
    while not root.exists() and root != root.parent:
        root = root.parent
    try:
        flags = os.statvfs(root).f_flag
    except OSError:
        return "Cannot inspect ASTRAL’s data drive. Check the folder permissions."
    if flags & os.ST_RDONLY:
        return "ASTRAL data is on a read-only drive. Choose a writable Linux data folder."
    if flags & getattr(os, "ST_NOEXEC", 8):
        return "The runtime data drive has noexec enabled. Use a Linux data folder that allows programs to run."
    return ""
