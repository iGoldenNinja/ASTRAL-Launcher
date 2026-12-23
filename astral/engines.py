"""Translate common options into the two upstream launch contracts."""
from __future__ import annotations
from contextlib import contextmanager, nullcontext
from dataclasses import dataclass
import json
from pathlib import Path
import os
import shutil
import subprocess

from . import ENGINES
from .core import (Problem, require, checked, output_path, private, cpus, game_folder, space, MIB, digest, atomic, regular)
from . import mods, hardware, payload, proton, preflight
from .saves import Vault
from . import stories

RUNS = ("play", "prepare", "check")
SETUP = {"vodka": ("compiler", "runtime"), "pengvin": ("mesa", "fsr4")}
SCALES = {"quality": "0.6666666666666666", "balanced": "0.58", "performance": "0.5"}


@dataclass
class Job:
    argv: list
    cwd: Path
    env: dict
    action: str
    save_data: Path | None = None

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
    stories.check_prefix(paths,prefix_dir(paths,cfg))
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


def pengvin_job(paths, cfg, action, game, directory, adapter, manifest=None):
    exe = payload.verified(payload.PENGVIN_EXE)
    require(os.access(exe, os.X_OK), "Extract to an executable Linux filesystem.")
    require(adapter.generation in (2, 3, 4), "Only an AMD RDNA 2, 3 or 4 card can start PengVIn.")
    env = pengvin_env(paths)
    vulkan = "radv"
    if action in RUNS:
        if manifest is None:
            manifest = preflight.driver_manifest(paths)
        if manifest != paths.radv:
            # PengVIn supports an explicit manifest for non-native builds. Never
            # stamp the portable driver as a local machine-optimized compilation.
            env["AMDGPU_ASIC_ID_TABLE_PATHS"] = str(manifest.parent)
            vulkan = '{ icd = '+json.dumps(str(manifest), ensure_ascii=False)+', family = "radv" }'
        for key in ("VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES", "VK_LOADER_DRIVERS_SELECT",
                    "VK_LOADER_DRIVERS_DISABLE"):
            env.pop(key, None)
    folder = private(paths.data / "pengvin")
    args = [str(exe)]
    options = {"paths.saves": paths.shared, "paths.cache": paths.cache/"pengvin/pipelines",
               "paths.logs": paths.state/"pengvin/runs", "paths.deps": paths.deps,
               "driver.vulkan": vulkan, "driver.gpu": adapter.pci}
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
        return "Proton and umu are missing. Choose Set up VODKA to install the missing components."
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
    problem = preflight.data_issue(paths)
    if problem:
        return "settings", problem
    if engine == "pengvin":
        return "play", preflight.driver_name(paths)+" · Ready for launch checks"
    else:
        if cfg["runner"] == "managed":
            steps = managed_steps(paths, cfg)
            if steps:
                return "managed", "Needed · "+setup_names(steps)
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
    issue = preflight.data_issue(paths)
    require(not issue, issue)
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
    manifest = None
    if engine == "pengvin":
        manifest = preflight.driver_manifest(paths)
        if manifest != paths.radv:
            preflight.check_library()
        chosen = hardware.probe(manifest)
        require(any(g.pci == adapter.pci and g.generation == adapter.generation for g in chosen.gpus),
                preflight.driver_name(paths)+" couldn’t see the selected GPU ("+adapter.pci+
                "). Check the 64-bit AMD driver and device permissions in Settings → System.")
        if cfg["pengvin_scale"] == "fsr4":
            require(adapter.generation == 4, "Choose a different upscaler. FSR 4 setup is restricted to RDNA 4.")
    vault = Vault(paths)
    vault.recover()
    private(paths.shared)
    with mods.session(paths, engine, game, cfg["trainer"], load=action != "prepare") as directory:
        if engine == "vodka":
            job = vodka_job(paths, cfg, action, game, directory)
        else:
            job = pengvin_job(paths, cfg, action, game, directory, adapter, manifest)
        if action == "play":
            # Resolve a pin only after runner, GPU, game and mod validation.
            # Never change the Wine prefix, cache or global XDG paths.
            if engine == "pengvin":
                original = "paths.saves="+str(paths.shared)
                require(job.argv.count(original)==1,"Missing PengVIn save location.")
                index = job.argv.index(original)
            job.save_data = stories.Book(paths).prepare(ENGINES[engine])
            if engine == "vodka":
                job.env["LARP_LINUX_DATA"] = str(job.save_data)
            else:
                job.argv[index] = "paths.saves="+str(job.save_data)
        yield job


def managed_steps(paths, cfg):
    """Snapshot only the missing managed components for an informed consent prompt."""
    if cfg["engine"] != "vodka" or cfg["runner"] != "managed":
        return ()
    steps = []
    if not proton.ready(paths):
        steps.append("proton")
    if not compiler_ready(paths, cfg):
        steps.append("compiler")
    return tuple(steps)


def setup_names(steps):
    return " + ".join("GE-Proton and umu" if step=="proton" else "shader compiler" for step in steps)


def setup_problem(paths, cfg, steps):
    if cfg["engine"] != "vodka" or cfg["runner"] != "managed":
        return "Choose ASTRAL setup for VODKA first. Your selected runtime has been kept."
    issue = preflight.data_issue(paths)
    if issue:
        return issue
    if "proton" in steps:
        location = proton.location(paths)
        if location.is_symlink() or location.exists():
            return "The existing ASTRAL runner looks incomplete. Keep a backup and move that runner aside before retrying."
    if "compiler" in steps:
        tools = [tool for tool in ("curl","cabextract","sha256sum") if not shutil.which(tool)]
        if tools:
            return "Missing compiler setup tools · "+", ".join(tools)+". Install the missing desktop dependencies in the setup guide."
    if "proton" in steps and paths.data.is_dir() and shutil.disk_usage(paths.data).free < 5120*MIB:
        return "Keep at least 5 GiB free on the ASTRAL data drive for Proton and its first run."
    return ""


def setup_report(paths, cfg, machine):
    """Local diagnostic only. No user paths, installs, game execution or network check."""
    lines = []
    issue = preflight.data_issue(paths)
    if issue:
        lines.append(issue)
    for key, title in ENGINES.items():
        lines.append(title+" · "+(machine.reason(key) or "GPU "+machine.choose(key).pci))
        try:
            folder = game_folder(cfg["game"], key)
        except (Problem, OSError) as e:
            lines.append("  Game folder · "+(str(e) if isinstance(e,Problem) and "absolute" not in str(e)
                                         else "Check folder permissions and path."))
        else:
            lines.append("  Game folder · Required files readable")
            note = preflight.game_notice(folder)
            if note:
                lines.append("  "+note)
        if key == "vodka":
            status = runner_problem(paths, cfg)
            lines.append("  Runner · "+cfg["runner"]+" · "+(status or "Detected"))
            lines.append("  Shader compiler · "+("Verified" if compiler_ready(paths, cfg) else "Missing · use Settings → Setup"))
            current = cfg|{"engine":"vodka"}
            steps = managed_steps(paths, current)
            if steps:
                lines.append("  "+(setup_problem(paths, current, steps) or "Choose Set up VODKA · "+setup_names(steps)))
        else:
            try:
                driver = preflight.driver_manifest(paths)
                if driver != paths.radv:
                    preflight.check_library()
                lines.append("  "+preflight.driver_name(paths)+" · "+
                             ("Manifest present" if driver == paths.radv else "Files verified and library loaded"))
                if not machine.reason(key):
                    gpu = machine.choose(key)
                    ok = any(d.pci == gpu.pci for d in hardware.probe(driver).gpus)
                    lines.append("  Selected GPU through private RADV · "+("Detected" if ok else "Unavailable"))
            except (Problem, OSError) as e:
                lines.append("  Driver · "+(str(e) if isinstance(e,Problem) else "Recheck the Linux package"))
    lines.append("Diagnostics only. Use Settings → Setup → Check setup to validate the engine.")
    return "\n".join(lines)
