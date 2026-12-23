#!/usr/bin/python3
"""Portable bootstrap, run with -I and no user pip modules."""
import argparse
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
sys.path.insert(0,str(ROOT))
os.umask(0o077)
if sys.platform != "linux" or sys.version_info < (3,11):
    sys.exit("Use Python 3.11 or newer on Linux. See FIRST-STEPS.md.")

from astral import VERSION, EDITION, ENGINES, core, channel, hardware, install, payload


def ui():
    try:
        from astral import window
        return window
    except (ImportError, ValueError) as e:
        raise core.Problem(f"Missing GTK 3 or Python bindings ({e}). See FIRST-STEPS.md for the setup command.") from e


def main():
    parser = argparse.ArgumentParser(prog="ASTRAL", description="ASTRAL for Linux · two engines, one library")
    actions = parser.add_mutually_exclusive_group()
    actions.add_argument("--version", action="store_true", help="Show the selected launcher version.")
    actions.add_argument("--self-test", action="store_true",help="Check this package and GTK bindings without a display.")
    actions.add_argument("--diagnose", action="store_true",help="Local hardware and eligibility report. No game is started.")
    actions.add_argument("--add-to-menu", action="store_true",help="Add this folder to your Linux application menu.")
    actions.add_argument("--check-setup", action="store_true",help="Report both local engine setups without downloading or starting a game.")
    actions.add_argument("--check-updates", action="store_true",help="Query public versions without downloading any packages.")
    actions.add_argument("--rollback", action="store_true",help="Choose the previous verified launcher on next start.")
    parser.add_argument("--original", action="store_true",help="Use this copy once instead of a newer installation.")
    args = parser.parse_args()
    if args.self_test:
        ui()
        payload.verify_all()
        core.require(core.digest(channel.PUB) == channel.KEY_HASH, "Unexpected release key.")
        print(f"ASTRAL Linux {VERSION} OK")
        return
    # Diagnostics invoked from a stable menu shortcut must describe the active copy.
    # Self-test above intentionally checks exactly the installation passed to it.
    if args.version or args.diagnose or args.check_updates or args.check_setup:
        if not args.original and os.geteuid()!=0:
            try:
                selected=install.selected(core.Paths.current())
                if selected and selected!=ROOT:
                    os.execv("/usr/bin/python3", ["/usr/bin/python3","-I","-B",
                             str(selected/"launch.py"),*sys.argv[1:]])
            except (core.Problem,OSError) as exc:
                print("Updated copy unavailable. Using the original.",exc,file=sys.stderr)
        if args.version:
            print(f"ASTRAL {VERSION} · {EDITION}")
            return
    if args.check_setup:
        from astral import engines
        paths = core.Paths.current()
        print(f"ASTRAL {VERSION} · {EDITION}")
        print(engines.setup_report(paths, core.load(paths), hardware.probe()))
        return
    if args.diagnose:
        machine = hardware.probe()
        print(f"ASTRAL {VERSION} · {EDITION}\n{machine.cpu} · {machine.threads} available CPUs · {machine.ram} GiB")
        for g in machine.gpus:
            print(f"{g.label} · Vulkan {g.api} · {g.pci}")
        for key,name in ENGINES.items():
            print(f"{name} · "+(machine.reason(key) or "Device eligible. Setup and gameplay untested."))
        return
    if args.check_updates:
        from astral import catalog
        statuses, _ = channel.scan()
        for key,text in statuses.items():
            print(f"{ENGINES.get(key,'ASTRAL')} · {text}")
        for (engine, _), check in catalog.scan(core.Paths.current()).items():
            label = f"{check.current.title} {check.current.version} · {ENGINES[engine]}"
            result = check.error or (f"{check.candidate.version} available" if check.candidate else "Up to date")
            print(label+" · "+result)
        return
    core.require(os.geteuid()!=0, "Start ASTRAL as your normal Linux user.")
    paths=core.Paths.current()
    note=""
    with paths.exclusive() as fd:
        if args.add_to_menu:
            print("Application menu entry added at", install.desktop(paths))
            return
        if args.rollback:
            from astral.saves import Vault
            vault=Vault(paths)
            vault.recover()
            core.require(install.pointers(paths)["current"], "The original launcher is already selected.")
            vault.backup("Before rollback")
            print("Selected",install.undo(paths) or "the original installation")
            return
        if not args.original:
            try:
                selected = install.selected(paths)
            except Exception as exc:
                note = f"Updated copy unavailable. Using the original. {exc}"
                selected = None
            if selected and selected != ROOT:
                # The lock closes on exec. The new launcher obtains its own lock.
                os.execv("/usr/bin/python3", ["/usr/bin/python3","-I","-B", str(selected/"launch.py")])
        return ui().run(paths, fd, note)


if __name__ == "__main__":
    try:
        main()
    except (OSError, core.Problem) as problem:
        print("ASTRAL · "+str(problem),file=sys.stderr)
        if len(sys.argv)==1 and (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")):
            try:
                ui().startup_error(str(problem))
            except Exception:
                pass
        sys.exit(1)
