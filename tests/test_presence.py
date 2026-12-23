"""Linux activity tests. Only disposable sockets and short test children are used."""
from __future__ import annotations

from contextlib import ExitStack
import json
import os
from pathlib import Path
import socket
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch, Mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from astral import core, presence as rpc, engines, jobs


class ActivityTests(unittest.TestCase):
    def setUp(self):
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.root = Path(self.stack.enter_context(tempfile.TemporaryDirectory()))
        self.paths = core.Paths(*(self.root/p for p in ("cfg", "data", "cache", "state"))).init()
        self.path = self.root / "discord-ipc-0"
        # Never search the user's runtime directory, even on a machine with Discord installed.
        self.candidates = self.stack.enter_context(patch.object(rpc, "_candidates",
                                                                return_value=(self.path,)))
        self.sender = rpc.Controller(self.paths)
        self.stack.callback(self.sender.stop)

    def listen(self):
        listener = self.stack.enter_context(socket.socket(socket.AF_UNIX, socket.SOCK_STREAM))
        listener.settimeout(3)
        listener.bind(str(self.path))
        listener.listen()
        return listener

    def read(self, peer, opcode):
        op, length = rpc.HEADER.unpack(rpc._read(peer, 8, None))
        self.assertEqual(op, opcode)
        self.assertLessEqual(length, 1024)
        return json.loads(rpc._read(peer, length, None))

    def until(self, status):
        end = time.monotonic()+3
        while self.sender.status() != status and time.monotonic() < end:
            time.sleep(.01)
        self.assertEqual(self.sender.status(), status)

    def accept(self, listener, full=True):
        peer, _ = listener.accept()
        self.stack.enter_context(peer)
        peer.settimeout(3)
        self.assertEqual(self.read(peer, 0), {"v":1, "client_id":"1580715605613351055"})
        rpc._send(peer, 3, {"ping":1})
        self.assertEqual(self.read(peer, 4), {"ping":1})
        rpc._send(peer, 1, {"evt":"READY", "data":{"user":{"name":"discarded"}}})
        message = self.read(peer, 1)
        self.assertEqual(message["cmd"],"SET_ACTIVITY")
        self.assertEqual(set(message), {"cmd","args","nonce"})
        args = message["args"]
        started = args["activity"]["timestamps"]["start"]
        self.assertLess(abs(started - time.time()), 15)
        self.assertEqual(args, {"pid":args["pid"], "activity":{"type":0,
            "name":"ASTRAL · Grand Theft Auto VI", "timestamps":{"start":started},
            "assets":{"large_image":rpc.IMAGE, "large_text":"ASTRAL · Grand Theft Auto VI"}}})
        self.assertIn("1580715605613351055/bc3841c04a49a1648e83262f6cc1be6e.png", rpc.IMAGE)
        rpc._send(peer, 1, {"cmd":"SET_ACTIVITY","nonce":"wrong"})
        rpc._send(peer, 1, {"cmd":"SET_ACTIVITY","nonce":message["nonce"],
                            "data":args["activity"] if full else {}})
        self.until("connected" if full else "partial")
        return peer, args

    def test_default_off_idle_and_malformed_preference(self):
        self.assertFalse(self.sender.enabled)
        with self.sender.play(71):
            self.assertEqual(self.sender.status(),"off")
        self.sender.set_enabled(True)
        self.assertEqual(self.sender.status(),"ready")
        self.assertTrue(rpc.Controller(self.paths).enabled)
        self.assertEqual(self.sender.preference.stat().st_mode & 0o777, 0o600)
        self.candidates.assert_not_called()
        self.sender.preference.write_bytes(b"on!")
        self.assertFalse(rpc.Controller(self.paths).enabled)
        self.sender.preference.unlink()
        self.sender.preference.symlink_to(self.root/"other")
        self.assertFalse(rpc.Controller(self.paths).enabled)
        with self.assertRaises(core.Problem):
            self.sender.set_enabled(False)
        self.assertFalse(self.sender.enabled)
        self.assertFalse((self.root/"other").exists())

    def test_opt_in_during_play_disconnect_and_silent_close(self):
        listener = self.listen()
        with self.sender.play(719):
            self.candidates.assert_not_called()
            self.sender.set_enabled(True)
            peer, first = self.accept(listener)
            self.assertEqual(first["pid"],719)
            self.sender.set_enabled(False)
            self.assertEqual(peer.recv(1),b"")
            self.assertFalse(rpc.Controller(self.paths).enabled)
            self.sender.set_enabled(True)
            peer, second = self.accept(listener, False)
            self.assertEqual(first, second)
        self.assertEqual(peer.recv(1), b"")
        self.assertEqual(self.sender.status(),"ready")

    def test_failed_preference_write_still_disconnects(self):
        listener = self.listen()
        self.sender.set_enabled(True)
        with self.sender.play(42):
            peer,_ = self.accept(listener)
            with patch.object(core,"atomic",side_effect=OSError), self.assertRaises(OSError):
                self.sender.set_enabled(False)
            self.assertEqual(peer.recv(1),b"")
            self.assertEqual(self.sender.status(),"off")

    def test_reconnect_and_interrupt_stalled_handshake(self):
        listener = self.listen()
        self.sender.set_enabled(True)
        with patch.object(rpc,"RETRY",.05), self.sender.play(11):
            peer,_ = self.accept(listener)
            peer.close()
            peer, _ = listener.accept()
            self.stack.enter_context(peer)
            peer.settimeout(2)
            self.read(peer,0)
        self.assertEqual(peer.recv(1), b"")

    def test_reject_wrong_uid_before_any_data(self):
        peer=Mock()
        peer.getsockopt.return_value=rpc.CREDENTIALS.pack(50,os.getuid()+1,os.getgid())
        with self.assertRaises(PermissionError):
            rpc._connect(peer,self.path)
        peer.sendall.assert_not_called()

    def test_malformed_frames_never_confirm_activity(self):
        for body in (b'{"evt":"ERROR"}', b']', b'[]', b'{"a":1,"a":2}', b'['*1600):
            left,right=socket.socketpair()
            with left, right:
                rpc._send(left,1,body)
                with self.assertRaises((core.Problem,ConnectionError)):
                    rpc._receive(right,time.monotonic()+1)
        for op, n in ((2,0),(1,core.MIB+1),(9,0)):
            left,right=socket.socketpair()
            with left, right:
                left.sendall(rpc.HEADER.pack(op,n))
                with self.assertRaises(ConnectionError):
                    rpc._receive(right,time.monotonic()+1)

    def test_play_child_pid_and_setup_exclusion(self):
        listener = self.listen()
        self.sender.set_enabled(True)
        with self.paths.exclusive() as fd:
            task = jobs.Task(self.paths,core.DEFAULTS,fd,presence=self.sender)
            for action in ("prepare","check","compiler","runtime","fsr4","mesa"):
                job = engines.Job(["/bin/true"], self.root, {}, action)
                self.assertEqual(task.execute(job),0)
            self.candidates.assert_not_called()
            with self.assertRaises(OSError):
                task.execute(engines.Job([str(self.root/"missing")], self.root, {}, "play"))
            self.candidates.assert_not_called()
            script = ("import os,time,pathlib; print(os.getpid(),flush=True); "
                      "exec('for _ in range(500):\\n if pathlib.Path(\"end\").exists(): break\\n time.sleep(.01)')")
            game = engines.Job([sys.executable,"-I","-c",script],self.root,{},"play")
            result = []
            child = threading.Thread(target=lambda:result.append(task.execute(game)))
            child.start()
            try:
                peer,args = self.accept(listener)
                self.assertNotEqual(os.getpid(),args["pid"])
            finally:
                (self.root/"end").touch()
                child.join(6)
            self.assertEqual(result,[0])
            self.assertEqual(list(task.lines), [str(args["pid"])])
            self.assertEqual(peer.recv(1),b"")
            self.assertEqual(self.sender.status(),"ready")


if __name__ == "__main__":
    unittest.main()
