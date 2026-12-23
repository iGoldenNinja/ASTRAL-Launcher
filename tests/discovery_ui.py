"""Run under Xvfb with a simulated device and a disposable player."""
from pathlib import Path
import os
import sys
import tempfile
import time
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from test_stories import seed, MACHINE
from astral import window as ui, channel, hardware, core, saves, stories
from gi.repository import Gdk, Gtk, GLib


def wait(condition):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        if condition():
            return
        time.sleep(.01)
    raise AssertionError("GTK discovery did not finish")


def answer(accept):
    def reply():
        for dialog in Gtk.Window.list_toplevels():
            if isinstance(dialog, Gtk.MessageDialog):
                dialog.response(Gtk.ResponseType.OK if accept else Gtk.ResponseType.CANCEL)
                return False
        return True
    GLib.timeout_add(30, reply)


assert os.geteuid() and os.getenv("DISPLAY") not in (None, "", ":0")
GLib.set_prgname("ASTRAL")
GLib.set_application_name("ASTRAL")
ui.font()
with tempfile.TemporaryDirectory(prefix="Save review ") as tmp, \
     patch.object(channel, "scan", side_effect=AssertionError("Unexpected network check")) as network, \
     patch.object(hardware, "probe", return_value=MACHINE), \
     patch.dict(os.environ, {"HOME": tmp, "WINEPREFIX": "", "VODKA_DATA_DIR": "", "LARP_DATA_DIR": ""}):
    parent = Path(tmp)
    paths = core.Paths(*(parent / sub / "astral-linux" for sub in ("config", "data", "cache", "state"))).init()
    cfg = core.DEFAULTS | dict(auto_checks=False, hint_seen=True, theme="night")
    core.save(paths, cfg)
    book = stories.Book(paths)
    book.main.recover()
    seed(book.main.root, "Player", "ASTRAL player only")
    before = saves.inspect(book.main.root).key
    portable = parent / "Games/VODKA 0.9/app/data" / saves.TITLE / "saves"
    other = parent / "cache/larp/data" / saves.TITLE / "saves"
    seed(portable, 3, "City", stamp=1798000050)
    seed(other, 15, "Across town", stamp=1798000000)
    origin = saves.inspect(portable).key
    with paths.exclusive() as fd:
        win = ui.Window(paths, fd)
        win.resize(910, 534)
        wait(lambda: win.machine is not None and "save-offer" in win.widgets)
        win.widgets["save-offer"].clicked()
        wait(lambda: "save-sources" in win.widgets and "start-latest" in win.widgets)
        exp = win.widgets["save-sources"]
        assert "2 found" in exp.get_label()
        assert exp.get_expanded()
        wait(lambda: win.widgets["import-source-0"].get_mapped())
        assert win.get_size().width <= 920
        if len(sys.argv) > 1:
            wait(lambda: win.widgets["import-source-0"].get_allocated_width() > 40)
            w, h = win.get_size()
            Gdk.pixbuf_get_from_window(win.get_window(), 0, 0, w, h).savev(sys.argv[1], "png", [], [])
        answer(False)
        win.widgets["import-source-0"].clicked()
        assert not win.busy and saves.inspect(book.main.root).key == before
        assert not book.main.history_list()
        answer(True)
        win.widgets["import-source-0"].clicked()
        wait(lambda: not win.busy and "start-latest" in win.widgets)
        assert saves.inspect(book.main.root).key == origin == saves.inspect(portable).key
        assert len(book.main.history_list()) == 1
        win.show_page("Home")
        assert "save-offer" not in win.widgets
        assert not network.called
        win.destroy()
print("PASS GTK detected two profiles on a blank ASTRAL player. Cancel left files untouched. Confirm imported one, kept its source and created a backup.")
