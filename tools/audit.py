#!/usr/bin/env python3
"""What the console's scenes draw, play and say, against what avedit draws, plays and says.

Every .xur in the editor's MEDIA is dumped once with Encore's xurdump (into xur-all/) and mined for the pictures
it draws and the sounds it plays. avedit's source is scanned for the names it uses - literally, or through a
format! pattern such as "{icon}_selected.png" - and the difference is the audit: art and sounds the console puts
on a screen that avedit draws without them.

Usage: python tools/audit.py [<dump>] [<xurdump>] [<schema>]
"""
import os, re, sys, subprocess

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

def literals(exts):
    return set(re.findall(r'"([A-Za-z0-9_./ -]+\.(?:' + exts + r'))"', src, re.I))

def patterns(exts):
    out = []
    for m in re.finditer(r'"([A-Za-z0-9_./ -]*\{[^{}]*\}[A-Za-z0-9_./ -]*)\.(?:' + exts + r')"', src):
        body = m.group(1)
        fixed = re.sub(r"\{[^{}]*\}", "", body)
        if len(fixed) < 4:
            continue
        out.append(re.compile("^" + re.sub(r"\{[^{}]*\}", "[^/]*", re.escape(body).replace(r"\{", "{").replace(r"\}", "}")) + r"\.(png|jpg)$", re.I))
    return out

PICS = literals("png|jpg")
PATS = patterns("png|jpg")

SFX = set(s.lower() for s in re.findall(r'sfx\("([^"]+)"\)', src))
SFX |= set(s.lower() for s in re.findall(r'play_named\("([^"]+)"\)', src))
SFX |= set(s.lower() for s in re.findall(r'music_want\s*=\s*Some\(\("([^"]+)"', src))
SFX |= set(s.lower() for s in re.findall(r'Slot::File\("([^"]+)"\)', src))
SFX |= set(s.lower() for s in re.findall(r'^\s{4}"([A-Za-z0-9_]+)",\s*$', src, re.M))
SFX |= set(s.lower() for s in re.findall(r'audio\.sfx\(&format!\("([a-z_]+)_', src))

def named_pic(p):
    n = p.split("/")[-1]
    return n in PICS or any(r.match(n) for r in PATS)

rows = []
for f in sorted(os.listdir(DUMP)):
    if not f.lower().endswith(".xur"):
        continue
    xml = os.path.join(OUT, os.path.splitext(f)[0] + ".xml")
    if not os.path.exists(xml):
        with open(xml, "wb") as fh:
            subprocess.run([XURDUMP, "xur", os.path.join(DUMP, f), "--schema", SCHEMA], stdout=fh, stderr=subprocess.DEVNULL)
    t = open(xml, encoding="utf-8", errors="replace").read()
    pics = sorted(set(re.findall(r'(?:ImagePath|TextureFileName)="([^"]+)"', t)))
    snds = sorted(set(re.findall(r'File="([^"]+\.xma)"', t)))
    mp = [p for p in pics if p.lower().endswith((".png", ".jpg")) and not named_pic(p)]
    ms = [s for s in snds if os.path.splitext(s)[0].lower() not in SFX]
    rows.append((f, pics, snds, mp, ms))

print("== pictures a scene draws that avedit never draws ==")
for f, _, _, mp, _ in rows:
    if mp:
        print("\n" + f)
        for p in mp:
            print("    " + p)
print("\n== sounds a scene plays that avedit never plays ==")
for f, _, _, _, ms in rows:
    if ms:
        print("\n" + f)
        for s in ms:
            print("    " + s)
print("\n%d scenes checked" % len(rows))
