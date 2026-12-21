"""Hardware eligibility. We require a real Vulkan adapter, even on mixed systems."""
from __future__ import annotations
from dataclasses import dataclass
from pathlib import Path
import os
import platform
import re
import shutil
import subprocess
import sys

from .core import Problem, require, cpus

AMD, NVIDIA = 0x1002, 0x10DE
# Match PengVIn bd66bed's MenuFacts::rdna. Don't guess by model name, VRAM or a sysfs card alone.
def rdna(device):
    if 0x7550 <= device <= 0x75FF:
        return 4
    if 0x7440 <= device <= 0x74FF or device in {0x15BF, 0x1900, 0x150E, 0x1586, 0x1114}:
        return 3
    if 0x73A0 <= device <= 0x743F or device in {0x1681, 0x164E}:
        return 2
    return 0


@dataclass(frozen=True)
class GPU:
    name: str
    vendor: int
    device: int
    api: str
    discrete: bool

    @property
    def generation(self):
        return rdna(self.device) if self.vendor == AMD else 0

    @property
    def pci(self):
        return f"{self.vendor:04x}:{self.device:04x}"

    @property
    def label(self):
        suffix = f" · RDNA {self.generation}" if self.generation else ""
        return f"{self.name}{suffix}"


def parse_adapters(text):
    found = []
    for block in re.split(r"(?m)^\s*GPU[0-9]+:\s*$", text)[1:]:
        fields = dict(re.findall(r"(?m)^[ \t]*([a-zA-Z]+)[ \t]*=[ \t]*([^\r\n]*)", block))
        kind = fields.get("deviceType", "").strip().removeprefix("VK_").removeprefix("PHYSICAL_DEVICE_TYPE_")
        if kind not in ("DISCRETE_GPU", "INTEGRATED_GPU"):
            continue
        try:
            vendor, card = (int(fields[key].strip(), 0) for key in ("vendorID", "deviceID"))
            api = fields["apiVersion"].strip()
            title = fields["deviceName"].strip()
            if not title or not card or not re.fullmatch(r"\d+\.\d+(\.\d+)?", api):
                continue
            if any(v in title.lower() for v in ("llvmpipe", "swiftshader", "lavapipe", "software rasterizer")):
                continue
            found.append(GPU(title[:136], vendor, card, api, kind == "DISCRETE_GPU"))
        except (KeyError, ValueError):
            continue
    return tuple(found)


@dataclass(frozen=True)
class Machine:
    cpu: str
    cpu_ok: bool
    threads: int
    ram: int
    gpus: tuple[GPU, ...]
    issue: str = ""

    def choose(self, engine):
        require(engine in ("vodka", "pengvin"), "Choose an engine.")
        if engine == "pengvin":
            choices = [g for g in self.gpus if g.generation in (2, 3, 4)]
            require(choices, "PengVIn requires AMD RDNA 2, 3 or 4. NVIDIA is supported by VODKA.")
            return max(choices, key=lambda g: (g.discrete, g.generation))
        choices = [g for g in self.gpus if g.vendor in (NVIDIA, AMD)]
        require(choices, self.issue or "VODKA needs a hardware Vulkan device from AMD or NVIDIA.")
        return max(choices, key=lambda g: g.discrete)

    def allowed(self, engine):
        require(self.cpu_ok, "An x86-64-v3 processor with AVX2 and 64-bit Linux is required.")
        return self.choose(engine)

    def reason(self, engine):
        try:
            self.allowed(engine)
            return ""
        except Problem as exc:
            return str(exc)


def x86_v3(cpuinfo):
    rows = re.findall(r"(?m)^flags\s*:\s*(.*)$", cpuinfo)
    flags = set.intersection(*(set(row.split()) for row in rows)) if rows else set()
    return {"avx", "avx2", "bmi1", "bmi2", "f16c", "fma", "movbe", "xsave",
            "sse4_1", "sse4_2", "popcnt", "ssse3", "cx16", "lahf_lm"}.issubset(flags) and bool(flags & {"abm", "lzcnt"})


def probe(icd=None):
    info = Path("/proc/cpuinfo").read_text(errors="replace")
    cpu = re.search(r"(?m)^model name\s*:\s*(.*)$", info)
    memory = re.search(r"MemTotal:\s+(\d+)", Path("/proc/meminfo").read_text())
    ready = sys.platform == "linux" and platform.machine() == "x86_64" and sys.maxsize > 2**32 and x86_v3(info)
    gpus, issue = (), ""
    vk = shutil.which("vulkaninfo")
    if not vk:
        issue = "Install vulkan-tools and refresh to check your graphics card."
    else:
        try:
            # Adapter enumeration needs no presentation surface. Even --summary can
            # otherwise activate XWayland or contact a compositor during startup.
            env = dict(os.environ, LC_ALL="C")
            for key in ("DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"):
                env.pop(key, None)
            if icd is not None:
                for key in ("VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES", "VK_LOADER_DRIVERS_SELECT",
                            "VK_LOADER_DRIVERS_DISABLE"):
                    env.pop(key, None)
                env["VK_DRIVER_FILES"] = str(icd)
                if (icd.parent/"amdgpu.ids").is_file():
                    env["AMDGPU_ASIC_ID_TABLE_PATHS"] = str(icd.parent)
            result = subprocess.run([vk, "--summary"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                    env=env, timeout=10, check=True)
            gpus = parse_adapters(result.stdout.decode(errors="replace"))
            if not gpus:
                issue = "No hardware Vulkan GPU found. Check your graphics driver and refresh."
        except (subprocess.SubprocessError, OSError):
            issue = "Vulkan did not respond. Check your 64-bit graphics driver and refresh."
    return Machine(cpu[1].strip() if cpu else "Unknown processor", ready, len(cpus()),
                   round(int(memory[1]) / 1048576) if memory else 0, gpus, issue)
