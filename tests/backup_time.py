"""Time one verified snapshot on local disk. Use synthetic data only."""
from pathlib import Path
import sys
import tempfile
import time
from test_runtime import core, saves, slot
with tempfile.TemporaryDirectory(prefix="backup-time-") as d:
    p=core.Paths(*(Path(d)/k for k in "abcd")).init()
    v=saves.Vault(p)
    for n in range(1,57):
        q=slot(v.root,n,n%2==0)
        (q/"0").write_bytes(bytes([n]) * 32768)
    t=time.perf_counter()
    info=v.backup("test")
    elapsed=time.perf_counter()-t
    original=saves.inspect(v.root,True)
    assert original.key==info["digest"]
    print("files",len(original.files),"size",original.size,"backup seconds",round(elapsed,3),flush=True)
    t=time.perf_counter()
    assert v.backup("dup")["id"]==info["id"]
    print("unchanged seconds",round(time.perf_counter()-t,3),flush=True)
