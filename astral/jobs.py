"""Run a single foreground task on a worker thread. No commands run through a shell."""
from __future__ import annotations

from collections import deque
from contextlib import nullcontext
from datetime import datetime
import os
import re
import selectors
import signal
import subprocess
import threading
import time

from . import engines, preflight, proton
from .core import MIB, Problem, atomic, private, read_bytes, require
from .saves import TITLE, inspect, count_label

ANSI = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*\x07)")
MAX_LOG = 1024 * 512


def clean(text):
    return "".join(c for c in ANSI.sub("", text) if c in "\n\t" or c.isprintable())


def tail(paths):
    p = paths.state / "launcher.log"
    return read_bytes(p, MAX_LOG+4096).decode(errors="replace")[-16000:] if p.exists() else ""


def remember(paths, message):
    now = datetime.now().astimezone().isoformat(timespec="seconds")
    p = paths.state / "launcher.log"
    old = read_bytes(p, MAX_LOG + 4096) if p.exists() else b""
    data = old + f"\n[{now}]\n{clean(message).strip()}\n".encode()
    atomic(p, data[-MAX_LOG:].decode(errors="ignore").encode())


def failed(output, code):
    if "no patched RADV" in output or "no Vulkan driver manifest" in output:
        return "PengVIn couldn’t find its AMD driver. Check Settings → Setup → RADV driver or reinstall the verified Linux package."
    entries = [line.strip() for line in clean(output).splitlines() if line.strip()]
    for prefix in ("VODKA:", "problem ", "pengvin:", "error:", "Error:"):
        for line in reversed(entries):
            if line.startswith(prefix):
                return line.removeprefix("problem").strip()[:550]
    if "appdata0.rpf" in output or "0x80000003" in output.lower():
        return "Check game_scarlett_master.exe and appdata0.rpf are together in the game folder."
    return "Process exited with code "+str(code)+". "+(entries[-1][:230] if entries else "Open the local log for details.")


class Task:
    def __init__(self, paths, cfg, lock_fd, report=lambda line: None, presence=None):
        self.presence = presence
        self.paths = paths
        self.cfg = cfg.copy()
        self.lock_fd = lock_fd
        self.report = report
        self.cancel = threading.Event()
        self.lines = deque(maxlen=1200)

    def _record(self, line):
        line = clean(line).strip()[-1800:]
        if line:
            self.lines.append(line)

    def execute(self, job):
        """Keep at most a short tail, coalesce status updates, stop only our preparation group."""
        started = time.monotonic()
        with subprocess.Popen(job.argv, cwd=job.cwd, env=job.env, pass_fds=(self.lock_fd,),
                              stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              start_new_session=True, bufsize=0) as proc:
            last, ended, stopped, partial = 0, None, None, b""
            play = self.presence if job.action == "play" else None
            activity = play.play(proc.pid) if play else nullcontext()
            with activity, selectors.DefaultSelector() as ready:
                ready.register(proc.stdout, selectors.EVENT_READ)
                while True:
                    now = time.monotonic()
                    code = proc.poll()
                    if job.action in ("check","compiler","runtime") and now-started > {"check":60,"compiler":240,"runtime":900}[job.action]:
                        self.cancel.set()
                    if self.cancel.is_set() and job.action != "play" and code is None:
                        try:
                            if stopped is None:
                                os.killpg(proc.pid, signal.SIGTERM)
                                stopped = now
                            elif now-stopped > 6:
                                os.killpg(proc.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                    if ready.select(0.15):
                        chunk = os.read(proc.stdout.fileno(), 16384)
                        if not chunk:
                            ready.unregister(proc.stdout)
                        rows = (partial + chunk).replace(b"\r", b"\n").split(b"\n")
                        partial = rows.pop()[-8192:]
                        for row in rows:
                            self._record(row.decode(errors="replace"))
                    if self.lines and now-last > .35:
                        self.report(self.lines[-1][:125])
                        last = now
                    if code is not None:
                        if ended is None:
                            if play:
                                play.stop()
                            ended = now
                        if not ready.get_map() or now-ended > 1.5:
                            self._record(partial.decode(errors="replace"))
                            break
        if stopped is not None:
            raise Problem("Preparation cancelled or timed out. No game was started.")
        if code:
            raise Problem(failed("\n".join(self.lines), code))
        return code

    def run(self, action):
        label = self.cfg["engine"]+" / "+action
        end = "Interrupted"
        try:
            with engines.plan(self.paths, self.cfg, action) as job:
                self.report("Running launch checks…" if action=="check" else "Starting…")
                self.execute(job)
            if action == "runtime":
                rows = "\n".join(self.lines).replace("\\","/")
                require("data_dir" in rows and "cache_dir" in rows and str(self.paths.shared) in rows
                        and str(self.paths.cache/"vodka") in rows,
                        "Runtime started but did not report the expected save and cache folders. Check the local log.")
            if action == "compiler":
                require(engines.compiler_ready(self.paths, self.cfg),
                        "VODKA did not verify the shader compiler. Retry compiler setup.")
            if action == "mesa":
                require(preflight.radv_ready(self.paths), "The build didn't produce the expected local AMD driver.")
                preflight.choose_local(self.paths, True)
            if action == "play":
                require(job.save_data is not None, "Could not check the active save folder.")
                saved = inspect(job.save_data/TITLE/"saves", True)
                where = "main saves" if job.save_data == self.paths.shared else "this separate story"
                end = f"Game closed. {count_label(len(saved.slots))} in {where}. Check your last save in game."
            else:
                end = {"check": "Local checks passed. Gameplay still needs a hardware test.",
                       "runtime": "VODKA started and reported the correct save and cache folders. No game was loaded.",
                       "prepare": "Shader preparation finished.",
                       "compiler": "Shader compiler installed and verified.",
                       "fsr4": "FSR 4 setup finished.",
                       "mesa": "Local RADV setup finished."}[action]
            if action == "check":
                note = preflight.game_notice(engines.game_folder(self.cfg["game"], self.cfg["engine"]))
                detail = preflight.driver_name(self.paths) if self.cfg["engine"] == "pengvin" else "VODKA"
                end = detail+" · "+end+(" "+note if note else "")
            return end
        except Exception as exc:
            end = str(exc)
            raise
        finally:
            remember(self.paths, label+"\n"+"\n".join(self.lines)+"\n"+end)


    def setup_vodka(self, approved):
        """Consent covers the named components and a config-only test, never Play."""
        cfg = self.cfg
        require(cfg["engine"] == "vodka" and cfg["runner"] == "managed",
                "Guided setup is only available with ASTRAL’s VODKA compatibility layer.")
        require(approved in (("proton",), ("compiler",), ("proton","compiler")),
                "Review the missing VODKA components before downloading.")
        needed = engines.managed_steps(self.paths, cfg)
        require(set(needed).issubset(approved), "Setup changed. Review the missing components again.")
        problem = engines.setup_problem(self.paths, cfg, needed)
        require(not problem, problem)
        phase = "Checking components"
        def notify(text):
            require(not self.cancel.is_set(), "Setup stopped. Verified components are kept for the next attempt.")
            self.report(text)
        try:
            if "proton" in needed:
                phase = "GE-Proton and umu"
                notify("Setting up GE-Proton and umu…")
                proton.setup(self.paths, notify)
                require(proton.ready(self.paths), "The local runner didn’t pass verification.")
                remember(self.paths, "vodka / setup · GE-Proton and umu verified")
            if "compiler" in needed:
                phase = "Microsoft shader compiler"
                notify("Setting up the Microsoft shader compiler…")
                self.lines.clear()
                self.run("compiler")
            phase = "VODKA runtime test"
            notify("Verifying the runtime and save paths without loading the game…")
            self.lines.clear()
            self.run("runtime")
            return "VODKA setup passed. The runtime verified its save and cache folders. No game was started."
        except Exception as exc:
            remember(self.paths, "vodka / setup · "+phase+" · "+str(exc))
            if self.cancel.is_set():
                raise Problem("Setup stopped or timed out. Verified components are kept. Retry in Settings → Setup.") from exc
            raise Problem(phase+" · "+str(exc)) from exc
