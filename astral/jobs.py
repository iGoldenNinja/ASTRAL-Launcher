"""Run a single foreground task on a worker thread. No commands run through a shell."""
from __future__ import annotations

from collections import deque
from datetime import datetime
import os
import re
import selectors
import signal
import subprocess
import threading
import time

from . import engines, preflight
from .core import MIB, Problem, atomic, private, read_bytes, require
from .saves import Vault, inspect, count_label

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
    entries = [line.strip() for line in clean(output).splitlines() if line.strip()]
    for prefix in ("VODKA:", "problem ", "pengvin:", "error:", "Error:"):
        for line in reversed(entries):
            if line.startswith(prefix):
                return line.removeprefix("problem").strip()[:550]
    if "appdata0.rpf" in output or "0x80000003" in output.lower():
        return "Check game_scarlett_master.exe and appdata0.rpf are together in the game folder."
    return "Process exited with code "+str(code)+". "+(entries[-1][:230] if entries else "Open the local log for details.")


class Task:
    def __init__(self, paths, cfg, lock_fd, report=lambda line: None):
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
            with selectors.DefaultSelector() as ready:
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
            if action == "mesa":
                require(preflight.radv_ready(self.paths), "The build didn't produce the expected local AMD driver.")
            if action == "play":
                saved = inspect(Vault(self.paths).root, True)
                end = f"Game closed. {count_label(len(saved.slots))} found. Check your last save in game."
            else:
                end = {"check": "Local checks passed. Gameplay still needs a hardware test.",
                       "runtime": "VODKA started and reported the correct save and cache folders. No game was loaded.",
                       "prepare": "Shader preparation finished.",
                       "compiler": "Shader compiler installed and verified.",
                       "fsr4": "FSR 4 setup finished.",
                       "mesa": "Local RADV setup finished."}[action]
            return end
        except Exception as exc:
            end = str(exc)
            raise
        finally:
            remember(self.paths, label+"\n"+"\n".join(self.lines)+"\n"+end)
