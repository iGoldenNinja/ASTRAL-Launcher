"""Translate common options into the two upstream launch contracts."""
from __future__ import annotations
from contextlib import contextmanager, nullcontext
from dataclasses import dataclass
from pathlib import Path
import os
import shutil
import subprocess

from . import ENGINES
from .core import (Problem, require, checked, output_path, private, cpus, game_folder, space, MIB, digest, atomic, regular)
from . import mods, hardware, payload, proton, preflight
from .saves import Vault, inspect

RUNS = ("play", "prepare", "check")
SETUP = {"vodka": ("compiler", "runtime"), "pengvin": ("mesa", "fsr4")}
SCALES = {"quality": "0.6666666666666666", "balanced": "0.58", "performance": "0.5"}


@dataclass
class Job:
    argv: list
    cwd: Path
    env: dict
    action: str

    def with_limit(self, n):
        cores = cpus()
        if self.action == "prepare" and 0 < n < len(cores):
            cmd = shutil.which("taskset")
            require(cmd, "Install util-linux to limit CPU use for shader preparation.")
            self.argv[:0] = [cmd, "--cpu-list", ",".join(str(i) for i in cores[:n])]
        return self


def clean_env():
    return {key: value for key, value in os.environ.items()
            if not key.startswith(("LARP_", "VODKA_", "PENGVIN_", "BASH_FUNC_"))
            and key not in ("WINEPREFIX", "WINE", "PROTONPATH", "BASH_ENV", "ENV",
                            "WINEDLLOVERRIDES", "WINEARCH", "GAMEID")}


def prefix_dir(paths, cfg):
    key = cfg["runner"]
    selected = cfg["prefix"] if key=="wine" else cfg["proton_prefix"] if key=="proton" else ""
    return Path(selected) if selected else paths.data/"prefixes"/key


def vodka_env(paths, cfg, base, directory, setup=False):
    env = clean_env()
    env.update(
        VODKA_RUNNER="wine" if cfg["runner"]=="wine" else "proton", VODKA_EXPECTED_CORE=str(base / "vodka.exe"),
        LARP_LINUX_DATA=str(paths.shared), LARP_LINUX_CACHE=str(paths.cache/"vodka"),
        LARP_LOG_FILE=str(paths.state/"vodka.log"),
        WINEPREFIX=str(prefix_dir(paths,cfg)),
        LARP_PERF_OVERLAY="1" if cfg["hud"] else "0",
        LARP_DISPLAY_MODE="borderless" if cfg["fullscreen"] else "windowed",
        LARP_VSYNC="1" if cfg["vsync"] else "0",
    )
    if cfg["runner"] == "managed" and not setup:
        runner_dir, custom = proton.checked(proton.location(paths))
        env["PATH"] = str(runner_dir)+os.pathsep+env.get("PATH","/usr/bin:/bin")
        env["PROTONPATH"] = str(custom)
        env["PYTHONNOUSERSITE"] = "1"
        env["PYTHONDONTWRITEBYTECODE"] = "1"
    if cfg["runner"] == "proton" and cfg["proton"]:
        env["PROTONPATH"] = cfg["proton"]
    if cfg["runner"] == "wine" and cfg["wine"]:
        env["WINE"] = cfg["wine"]
    if cfg["resolution"] != "auto":
        env["LARP_RESOLUTION"] = cfg["resolution"]
    if cfg["fps"] != "default":
        env["LARP_FRAME_RATE"] = cfg["fps"]
    if directory is not None:
        env["LARP_MODS_DIR"] = str(directory)
    else:
        env["LARP_NO_MODS"] = "1"
    scale = cfg["vodka_scale"]
    if scale != "default":
        env["LARP_UPSCALER"] = scale
        env["LARP_UPSCALER_SCALE"] = SCALES[cfg["quality"]]
        if cfg["graphics"]:
            require(Path(cfg["graphics"]).is_dir(), "Select a valid folder for the optional graphics libraries.")
            env["LARP_"+scale.upper()+"_PATH"] = cfg["graphics"]
    return env


def vodka_job(paths, cfg, action, game, directory):
    base = payload.vodka(paths)
    env = vodka_env(paths, cfg, base, directory, setup=action=="compiler")
    args = ["/bin/bash"]
    if action == "compiler":
        args += ["linux/setup.sh", "--install-compiler"]
    elif action == "runtime":
        args += ["linux/run.sh", "--config"]
    else:
        args.append("linux/run.sh")
        if action == "check":
            args.append("--print-env")
        if action == "prepare":
            args += ["--prepare", cfg["preparation"]]
        args.append(str(game))
    return Job(args, base, env, action).with_limit(cfg["workers"])


def pengvin_env(paths):
    env = clean_env()
    # No accidental use of the standalone PengVIn install or desktop profiles.
    for key, parent in (("CONFIG", paths.config), ("CACHE", paths.cache),
                        ("DATA", paths.data), ("STATE", paths.state)):
        env["XDG_"+key+"_HOME"] = str(private(parent / "pengvin"))
    return env


def pengvin_job(paths, cfg, action, game, directory, adapter):
    exe = payload.verified(payload.PENGVIN_EXE)
    require(os.access(exe, os.X_OK), "Extract to an executable Linux filesystem.")
    require(adapter.generation in (2, 3, 4), "Only an AMD RDNA 2, 3 or 4 card can start PengVIn.")
    env = pengvin_env(paths)
    folder = private(paths.data / "pengvin")
    args = [str(exe)]
    options = {"paths.saves": paths.shared, "paths.cache": paths.cache/"pengvin/pipelines",
               "paths.logs": paths.state/"pengvin/runs", "paths.deps": paths.deps,
               "driver.vulkan": "radv", "driver.gpu": adapter.pci}
    if action in SETUP["pengvin"]:
        args += ["setup", action]
    else:
        args += ["shaders" if action == "prepare" else "run", "--game", str(game)]
        if action == "check":
            args += ["--dry-run"]
        if action != "prepare":
            args += ["--precompile", cfg["precompile"]]
        options.update({
            "title.mods": directory, "display.output": "monitor" if cfg["resolution"]=="auto" else cfg["resolution"],
            "display.fullscreen": str(cfg["fullscreen"]).lower(),
            "display.vsync": str(cfg["vsync"]).lower(),
            "display.perf_hud": "mini" if cfg["hud"] else "off",
            "display.perf_hud_corner": "top_right",
            "display.upscaler": cfg["pengvin_scale"], "display.upscaler_quality": cfg["quality"],
        })
        if cfg["fps"] != "default":
            options["display.frame_interval"] = f"{1000/int(cfg['fps']):.6f}"
    # ASTRAL owns these one-run flags. Never silently load a standalone profile.
    config = paths.config / "pengvin" / "astral.toml"
    if not config.exists():
        atomic(config, b"# ASTRAL for Linux. Shared display choices are passed per launch.\n")
    regular(config, MIB)
    args += ["--profile", "default", "--config", str(config)]
    for key, val in options.items():
        args += ["--set", f"{key}={val}"]
    if action == "prepare":
        args.append("compile")
        if cfg["precompile"] == "first":
            args.append("--first-uses")
    return Job(args, folder, env, action).with_limit(cfg["workers"])


def compiler_ready(paths, cfg):
    prefix = prefix_dir(paths,cfg)
    for base in (payload.vodka_dir(paths), prefix/"drive_c/windows/system32", prefix/"pfx/drive_c/windows/system32"):
        dll=base/"d3dcompiler_47.dll"
        try:
            if dll.is_file() and not dll.is_symlink() and digest(dll,32*MIB)==payload.COMPILER:
                return True
        except (Problem,OSError):
            continue
    return False


def runner_problem(paths,cfg):
    if cfg["runner"]=="managed" and not proton.ready(paths):
        return "Set up Proton or choose an existing compatibility layer."
    if cfg["runner"]=="proton" and not shutil.which("umu-run"):
        return "Install umu-launcher or choose an existing Wine prefix."
    if cfg["runner"]=="wine" and not cfg["prefix"]:
        return "Choose an initialized 64-bit Wine prefix."
    return ""


def next_step(paths, cfg, machine):
    """Cheap UI guidance. The start path independently checks hardware and files."""
    engine = cfg["engine"]
    if not cfg["game"]:
        return "settings", "Choose your game folder to get started."
    try:
        game_folder(cfg["game"], engine)
    except (Problem, OSError) as exc:
        return "settings", str(exc)
    if machine is None:
        return "probe", "Checking your graphics card…"
    reason = machine.reason(engine)
    if reason:
        return "probe", reason
    if engine == "pengvin":
        if not preflight.radv_ready(paths):
            return "mesa", "Build PengVIn’s local RADV driver in Settings."
    else:
        issue=runner_problem(paths,cfg)
        if issue:
            return "settings", issue
        if not compiler_ready(paths,cfg):
            return "compiler", "Install the verified shader compiler in Settings."
    return "play", "Ready for launch checks"


@contextmanager
def plan(paths, cfg, action):
    cfg = checked(cfg)
    engine = cfg["engine"]
    require(action in RUNS + SETUP[engine], "Unsupported action for this engine.")
    adapter = None
    if action in ("play", "prepare") or engine == "pengvin":
        # Recheck at action time, including hot unplug and an old saved selection.
        adapter = hardware.probe().allowed(engine)
    if engine=="vodka" and action!="compiler":
        issue=runner_problem(paths,cfg)
        require(not issue,issue)
        require(compiler_ready(paths,cfg),"Go to Settings → Setup and choose Set up compiler before starting VODKA.")
    if action not in RUNS:
        if action == "mesa":
            missing = preflight.missing()
            require(not missing or preflight.radv_ready(paths),
                    "Missing build tools. See Settings → Build requirements. Install "+", ".join(missing)+".")
            space(paths.data, 6*1024*MIB)
        if action == "fsr4":
            require(adapter.generation == 4, "This preview offers FSR 4 setup on RDNA 4 only.")
        if engine == "vodka":
            yield vodka_job(paths, cfg, action, None, None)
        else:
            yield pengvin_job(paths, cfg, action, None, None, adapter)
        return
    game = game_folder(cfg["game"], engine)
    if engine == "pengvin" and action != "check":
        require(preflight.radv_ready(paths), "Build the local RADV driver in Settings before launching PengVIn.")
        if cfg["pengvin_scale"] == "fsr4":
            require(adapter.generation == 4, "Choose a different upscaler. FSR 4 setup is restricted to RDNA 4.")
    vault = Vault(paths)
    vault.recover()
    private(paths.shared)
    with mods.session(paths, engine, game, cfg["trainer"], load=action != "prepare") as directory:
        if engine == "vodka":
            job = vodka_job(paths, cfg, action, game, directory)
        else:
            job = pengvin_job(paths, cfg, action, game, directory, adapter)
        if action == "play":
            vault.backup("Before "+ENGINES[engine])
        yield job
