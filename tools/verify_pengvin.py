"""Offline release evidence for this PengVIn source. Requires Git and OpenSSL 3.

Checks the requested repository ID, first identity endorsement, single delegate,
parent-linked signed reference history, main head and exact archive content.
Never connects to a node, creates a Radicle profile, installs or runs an engine.
This is a fixed historical check, not an alternate network client.
"""
from pathlib import Path
import hashlib
import json
import os
import subprocess
import sys
import tarfile
import tempfile

RID="z2K8fticzSEZb5PF9YDFk2GHY3V3b"
DELEGATE="z6MkkqggdCL9gzKmDcrEYVjT4NW5TbB8E6jmkrnW34sj9oih"
ROOT="d46a0e37432b76d7589eca41e84a4f349a6ab68d"
SIGNED="90105a249a52d38d5ad253b97bbbfff1b6980c7e"
HEAD="bd66bedcb0c35edd55cee7e90a3a0a9e207dce47"
PINS={"pengvin-main.bundle":"1b1cad20aeb68d4625f1b91d3a5ddfd5cdc68ebf78d35d093f8664e236454375",
      "pengvin-signature.bundle":"507c9593bfa0562ea439401142a1d281558a141e75948d28f84af321fba9c24a",
      "pengvin-src.tar":"5483fcc255946c151b60008739d5fef8101c0136682247f8966d51fab46e0330"}


def require(ok,name):
    if not ok: raise SystemExit("Unexpected "+name)


def multibase(text):
    # Radicle displays the public identity and node ID as multibase base58btc.
    require(text.startswith("z") and 2<=len(text)<=128,"identifier encoding")
    alphabet="123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    n=0
    for c in text[1:]: n=n*58+alphabet.index(c)
    return bytes(len(text[1:])-len(text[1:].lstrip("1")))+n.to_bytes((n.bit_length()+7)//8,"big")


def contents(path):
    results={}
    with tarfile.open(path) as t:
        for m in t:
            if m.isdir(): continue
            require(m.isfile() and m.name not in results,"archive entry")
            with t.extractfile(m) as f:
                results[m.name]=(bool(m.mode & 0o111),hashlib.file_digest(f,"sha256").hexdigest())
    return results


def check(source,work):
    for name,sha in PINS.items():
        with (source/name).open("rb") as f:
            require(hashlib.file_digest(f,"sha256").hexdigest()==sha,name)
    def git(*args):
        return subprocess.check_output(["git","-c","core.autocrlf=false","-c","core.hooksPath=/dev/null",
                                        *args],cwd=work,env=env)
    def blob(ref):
        return git("cat-file","blob",ref)
    def verify(message,signature):
        require(len(signature)==64,"signature length")
        (work/"record").write_bytes(message)
        (work/"signature").write_bytes(signature)
        subprocess.run(["/usr/bin/openssl","pkeyutl","-verify","-pubin","-keyform","DER","-inkey","delegate.der",
                        "-sigfile","signature","-rawin","-in","record"],cwd=work,env=env,check=True,stdout=subprocess.DEVNULL)

    env={"PATH":"/usr/bin:/bin","HOME":str(work),"LC_ALL":"C","GIT_CONFIG_NOSYSTEM":"1"}
    git("init","-q","-b","main")
    for f in ("pengvin-main.bundle","pengvin-signature.bundle"):
        git("bundle","unbundle",str(source/f))
    git("fsck","--strict","--no-dangling",HEAD,ROOT,SIGNED)
    require(multibase(RID).hex()==git("rev-parse",ROOT+":embeds/radicle.json").decode().strip(),"identity blob")
    doc=json.loads(blob(ROOT+":embeds/radicle.json"))
    require(doc["delegates"]==["did:key:"+DELEGATE] and doc["threshold"]==1,"initial delegate")
    require(doc["payload"]["xyz.radicle.project"]["name"]=="PengVIn","project")
    key=multibase(DELEGATE)
    require(len(key)==34 and key[:2]==b"\xed\x01","Ed25519 public key")
    # Standard RFC 8410 subjectPublicKeyInfo encoding, with the raw 32-byte public key.
    (work/"delegate.der").write_bytes(bytes.fromhex("302a300506032b6570032100")+key[2:])
    first=json.loads(blob(ROOT+":0"))
    require(first["blob"]==multibase(RID).hex() and first["parent"] is None,"root")
    verify(multibase(RID),multibase(first["signature"]))
    print("PASS requested repository ID, initial signed identity and maintainer")
    chain=git("rev-list","--parents",SIGNED).decode().splitlines()
    require(len(chain)==129,"history length")
    for row in chain:
        oid,*parents=row.split()
        require(len(parents)<=1,"reference parent")
        data=blob(oid+":refs")
        verify(data,blob(oid+":signature"))
        entries=[e.split(" ",1) for e in data.decode().splitlines()]
        refs={name:v for v,name in entries}
        require(len(refs)==len(entries) and refs.get("refs/rad/root")==ROOT and refs.get("refs/rad/id")==ROOT,"repository binding")
        require(refs.get("refs/rad/sigrefs-parent")==next(iter(parents),None),"signed parent")
        if oid==SIGNED: require(refs["refs/heads/main"]==HEAD,"signed main revision")
    print("PASS",len(chain),"signed reference records and parents, main",HEAD)
    git("archive","--format=tar","--output=from-git.tar",HEAD)
    expected=contents(work/"from-git.tar")
    require(expected==contents(source/"pengvin-src.tar"),"source files or executable flags")
    print("PASS",len(expected),"files with matching contents and executable flags")


if __name__=="__main__":
    with tempfile.TemporaryDirectory(prefix="astral-proof-") as folder:
        check(Path(sys.argv[1]).resolve(),Path(folder))
