"""Exercise the exact commit and read routines from both pinned upstream source archives."""
from pathlib import Path
import subprocess
import sys
import tempfile
import tarfile
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import core, saves


def read(tar, suffix, pin):
    with tarfile.open(tar) as f:
        entries=[i for i in f if i.name.endswith(suffix)]
        assert len(entries)==1, entries
        content=f.extractfile(entries[0]).read()
    import hashlib
    assert hashlib.sha256(content).hexdigest()==pin
    return content.decode()


def chunk(text,start,end):
    return text[text.index(start):text.index(end,text.index(start))]


def generate(vodka,pg):
    layout=read(vodka,"crates/larp-hle/src/modules/xgamesave/layout.rs","ccf63d2d820bf48a7febf4148d38d66e30583b1d52f8e013c8ac8b8d2da85d58")
    vc=read(vodka,"crates/larp-hle/src/modules/xgamesave.rs","214586b7820fd69a0e3d4480424f0a18a0799514bb13ef4f603ac11894af0559")
    pc=read(pg,"crates/pengvin-hle/src/modules/xgamesave.rs","fc257550e00f312668ddf9822887d2dba5496d9b84d1c52e05eb4c70785cec04")
    return '''#![allow(dead_code)]
mod v {
mod layout {
'''+layout+'''}
use layout::*;
use std::{path::{Path,PathBuf},io::Write};
'''+chunk(vc,"enum Source<","fn versioned_folder")+'''
pub fn make(base:&Path, name:&str, i:u64){
    let dir=container_dir(base,name);
    commit(&dir,i,name,"Synthetic", &[("save",Source::Data(b"VODKA")),("header",Source::Data(b"example"))]).unwrap();
}
pub fn read(base:&Path, name:&str, i:u64){
    let dir=container_dir(base,name).join(format!("v{i}"));
    let m=complete_manifest(&dir).unwrap().unwrap();
    assert_eq!(m.name,name); assert_eq!(m.display,"Synthetic"); assert_eq!(m.blobs,["save","header"]);
    assert_eq!(std::fs::read(dir.join("0")).unwrap(),b"PengVIn");
}
}
mod p {
use std::{path::{Path,PathBuf},io::Write};
'''+''.join(line+'\n' for line in pc.splitlines() if line.startswith(("const READABLE: ","const MANIFEST: ")))+\
          chunk(pc,"fn file_name(","fn decode(")+\
          chunk(pc,"fn container_dir(","fn story_save(")+\
          chunk(pc,"fn manifest(","fn current(")+\
          chunk(pc,"fn step()","fn containers(")+'''
pub fn read(base:&Path, name:&str, i:u64){
    let dir=container_dir(base,name).join(format!("v{i}"));
    let (n,d,b)=load(&dir).unwrap().unwrap();
    assert_eq!(name,n);assert_eq!(d,"Synthetic");assert_eq!(b,["save","header"]);
    assert_eq!(std::fs::read(dir.join("0")).unwrap(),b"VODKA");
    assert_eq!(std::fs::read(dir.join("blobs")).unwrap(),[2u8,0,0,0]);
}
pub fn make(base:&Path,name:&str,i:u64){
    let dir=container_dir(base,name);
    commit(&dir,i,name,"Synthetic",&[("save",Source::Data(b"PengVIn")),("header",Source::Data(b"example"))]).unwrap();
}
}
fn main(){
    let path=std::env::args_os().nth(1).unwrap();
    let root=std::path::Path::new(&path);
    let i=std::env::args().nth(2).unwrap().parse::<u64>().unwrap();
    for name in ["SARC0000","SARC0001","SARC0015","Profile/Settings.v2"]{
        if i%2==0 {p::make(root,name,i);v::read(root,name,i);}
        else {v::make(root,name,i);p::read(root,name,i);}
    }
}'''


if __name__=="__main__":
    with tempfile.TemporaryDirectory(prefix="astral-save-interop-") as d:
        root=Path(d)
        generated=root/"codec.rs"
        generated.write_text(generate(sys.argv[1],sys.argv[2]))
        subprocess.run(["rustc","--edition=2024",str(generated),"-o",str(root/"codec")],check=True)
        paths=core.Paths(*(root/k for k in ("config","data","cache","state"))).init()
        vault=saves.Vault(paths)
        outside=root/"source"/saves.TITLE/"saves"
        with paths.exclusive():
            for i in range(1,15):
                target=outside if i==1 else vault.root
                subprocess.run([str(root/"codec"),str(target/saves.XUID/saves.SCID),str(i)],check=True)
                if i==1:
                    initial=vault.import_from(root/"source")
                    assert initial.key==saves.inspect(outside).key
                state=saves.inspect(vault.root)
                assert len(state.slots)==4 and all(s[2]==i for s in state.slots)
                vault.backup("After "+str(i))
            records=vault.history_list()
            assert len(records)==9 and records[-1]["digest"]==initial.key
            vault.restore(records[-1]["id"])
            assert saves.inspect(vault.root).key==initial.key==saves.inspect(outside).key
            vault.restore(records[0]["id"])
            assert saves.inspect(vault.root).key==state.key
            print("PASS · 56 upstream writes and cross-reads, both count formats, 14 snapshots, nine retained, first and latest restored")
