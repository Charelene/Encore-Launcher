#!/usr/bin/env python3
"""What the console's scenes draw, play and say, against what avedit draws, plays and says.

Every .xur in the editor's MEDIA is dumped with Encore's xurdump and mined for the pictures it draws
(ImagePath / TextureFileName), the sounds it plays (File="..."), and its elements. avedit's source is scanned for
the names it uses - literally, or through a format! pattern - and the difference is the audit: art and sounds the
console shows on a screen the clone draws without them.

Usage: python tools/audit.py [<dump>] [<xurdump>] [<schema>]
"""
import os, re, sys, subprocess, collections

DUMP = sys.argv[1] if len(sys.argv) > 1 else r"S:\DevCache\avedit-pack\avedit\dump\AvatarEditor\AvatarEditor.xex.MEDIA"
XURDUMP = sys.argv[2] if len(sys.argv) > 2 else r"S:\DevCache\target\encore\debug\xurdump.exe"
SCHEMA = sys.argv[3] if len(sys.argv) > 3 else r"S:\Forza\Projects\Encore-Launcher\tools\xur\schema"
OUT = r"S:\DevCache\avedit-pack\avedit\xur-all"
SRC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src")
os.makedirs(OUT, exist_ok=True)

src = ""
for dp, _, fs in os.walk(SRC):
    for f in fs:
        if f.endswith(".rs"):
            src += open(os.path.join(dp, f), encoding="utf-8").read()
literal = set(re.findall(r'"([A-Za-z0-9_./ -]+\.(?:png|jpg))"', src, re.I))
pat = []
for m in re.finditer(r'"([A-Za-z0-9_./ -]*\{[A-Za-z0-9_]*\}[A-Za-z0-9_./ -]*)\.(?:png|jpg)"', src):
    body = re.escape(m.group(1))
    if len(re.sub(r"\\\{[^}]*\\\}", "", body)) >= 4:
        pat.append(re.compile("^" + re.sub(r"\\\{[^}]*\\\}", "[^/]*", body) + r"\.(png|jpg)$", re.I))
sfx = set(re.findall(r'sfx\("([^"]+)"\)', src))
for m in re.finditer(r'"([A-Za-z0-9_./ -]*\{[A-Za-z0-9_]*\}[A-Za-z0-9_./ -]*)\.xma"', src):
    body = re.escape(m.group(1))
    if len(re.sub(r"\\\{[^}]*\\\}", "", body)) >= 4:
        pat.append(re.compile("^" + re.sub(r"\\\{[^}]*\\\}", "[^/]*", body) + r"\.xma$", re.I))

def named(name):
    n = name.split("/")[-1]
    if n in literal: return True
    return any(p.match(n) for p in pat)

rows = []
for f in sorted(os.listdir(DUMP)):
    if not f.lower().endswith(".xur"): continue
    xml = os.path.join(OUT, os.path.splitext(f)[0] + ".xml")
    if not os.path.exists(xml):
        with open(xml, "wb") as fh:
            subprocess.run([XURDUMP, "xur", os.path.join(DUMP, f), "--schema", SCHEMA], stdout=fh, stderr=subprocess.DEVNULL)
    try:
        t = open(xml, encoding="utf-8", errors="replace").read()
    except OSError:
        continue
    pics = sorted(set(re.findall(r'(?:ImagePath|TextureFileName)="([^"]+)"', t)))
    snds = sorted(set(re.findall(r'File="([^"]+\.xma)"', t)))
    missing_pics = [p for p in pics if p.lower().endswith((".png", ".jpg")) and not named(p)]
    missing_snds = [s for s in snds if os.path.splitext(s)[0] not in sfx]
    rows.append((f, pics, snds, missing_pics, missing_snds))

print("== per scene: pictures it draws that avedit never draws ==")
for f, pics, snds, mp, ms in rows:
    if mp:
        print(f"\n{f}  ({len(pics)} pictures, {len(mp)} missing)")
        for p in mp: print("   ", p)
print()
print("== per scene: sounds it plays that avedit never plays ==")
for f, pics, snds, mp, ms in rows:
    if ms:
        print(f"\n{f}")
        for s in ms: print("   ", s)
print()
print(f"{len(rows)} scenes checked")
