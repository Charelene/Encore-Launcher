#!/usr/bin/env python3
"""Check the grid and popup transition tables in src/avedit/ui.rs against the scenes' own dumps.

avedit moves each screen on the frames, offsets, depths and opacities its .xur gives it, transcribed by hand
into `Scene` and `Popup` tables. This compares every one of those numbers with the scene dump it came from:
the eight In/Out frame pairs (LeftIn..BackwardOut) and each `items` timeline key's offset, depth, opacity and
easing.

The dumps are xurdump's (Encore's tools/xur) text output for AvatarEditor.xex.MEDIA:

    xurdump xur GridMain.xur --schema <schema> > GridMain.xml     (likewise Grid, Grid2x3, HeightAndWidth,
    Dialog, MessageBox, Tutorial, Progress)

Usage: python tools/verify-scenes.py <dump-dir>      (default: as on this PC)
"""

import re, os, sys

XUR = sys.argv[1] if len(sys.argv) > 1 else r"S:\DevCache\avedit-pack\avedit\xur-out"
SRC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src", "avedit", "ui.rs")
src = open(SRC, encoding="utf-8").read()

def rust_keys(block):
    out = []
    for km in re.finditer(r"(tk|tke)\(\s*([-\d.]+)\s*,\s*([-\d.]+)\s*,\s*([-\d.]+)\s*,\s*([-\d.]+)\s*\)", block):
        out.append((float(km.group(2)), float(km.group(3)), float(km.group(4)), float(km.group(5)), km.group(1) == "tke"))
    return out

def parse_scene(name):
    m = re.search(r"static " + name + r": Scene = Scene \{\s*keys: &\[(.*?)\],\s*ranges: \[(.*?)\],\s*\};", src, re.S)
    if not m:
        return None
    ranges = [tuple(float(x) for x in r) for r in re.findall(r"\(\s*([-\d.]+)\s*,\s*([-\d.]+)\s*\)", m.group(2))]
    return rust_keys(m.group(1)), ranges

def parse_popup(name):
    m = re.search(r"static " + name + r": Popup = Popup \{\s*keys: &\[(.*?)\],\s*in_frames: \((\s*[-\d.]+)\s*,\s*([-\d.]+)\),\s*out_frames: \(([-\d.]+)\s*,\s*([-\d.]+)\)", src, re.S)
    if not m:
        return None
    return rust_keys(m.group(1)), (float(m.group(2)), float(m.group(3))), (float(m.group(4)), float(m.group(5)))

def parse_xur(path, timeline_name):
    txt = open(path, encoding="utf-8").read()
    frames = re.search(r"^\s*frames: (.*)$", txt, re.M).group(1)
    fr = {n: float(f) for n, f in re.findall(r"(\w+)@(\d+)", frames)}
    tl = re.search(r"timeline " + timeline_name + r": (.*)$", txt, re.M).group(1)
    keys = []
    for part in tl.split("|"):
        mm = re.match(r"\s*(\d+)(?:/(\w+))?:(.*)", part)
        if not mm:
            continue
        pos = re.search(r"Position=\(([-\d.]+),([-\d.]+),([-\d.]+)\)", mm.group(3))
        op = re.search(r"Opacity=([-\d.]+)", mm.group(3))
        if pos:
            keys.append((float(mm.group(1)), float(pos.group(1)), float(pos.group(2)), float(pos.group(3)),
                         float(op.group(1)) if op else 1.0, mm.group(2) == "ease"))
    return fr, keys

RANGES = ["LeftIn", "LeftOut", "RightIn", "RightOut", "ForwardIn", "ForwardOut", "BackwardIn", "BackwardOut"]
bad = 0

def check_keys(tag, mine, xkeys):
    global bad
    xm = {k[0]: k for k in xkeys}
    for k in mine:
        f = k[0]
        if f not in xm:
            print(f"  {tag}: key {f} is not in the scene's timeline"); bad += 1; continue
        x = xm[f]
        if abs(k[1] - x[1]) > 0.02 or abs(k[2] - x[3]) > 0.001 or abs(k[3] - x[4]) > 0.001 or k[4] != x[5]:
            print(f"  {tag}: key {f} ui.rs x={k[1]} z={k[2]} a={k[3]} ease={k[4]} | scene x={x[1]} z={x[3]} a={x[4]} ease={x[5]}"); bad += 1

for name, file, tl in [("GRID_MAIN_SCENE", "GridMain.xml", "items"), ("GRID_SCENE", "Grid.xml", "items"),
                       ("GRID_2X3_SCENE", "Grid2x3.xml", "Items"), ("HEIGHT_WIDTH_SCENE", "HeightAndWidth.xml", "items")]:
    got = parse_scene(name)
    fr, xkeys = parse_xur(os.path.join(XUR, file), tl)
    print(f"== {name} vs {file} ==")
    for i, r in enumerate(RANGES):
        want = (fr[r], fr[r + "End"])
        if abs(got[1][i][0] - want[0]) > 0.001 or abs(got[1][i][1] - want[1]) > 0.001:
            print(f"  range {r}: ui.rs {got[1][i]} vs scene {want}"); bad += 1
    check_keys(name, got[0], xkeys)

for name, file, tl in [("POPUP_DIALOG", "Dialog.xml", "items"), ("POPUP_MESSAGE", "MessageBox.xml", "items"),
                       ("POPUP_TUTORIAL", "Tutorial.xml", "items"), ("POPUP_PROGRESS", "Progress.xml", "XuiScene1")]:
    got = parse_popup(name)
    fr, xkeys = parse_xur(os.path.join(XUR, file), tl)
    print(f"== {name} vs {file} ==")
    for label, mine, names in (("in", got[1], ("ForwardIn", "ForwardInEnd")), ("out", got[2], ("ForwardOut", "ForwardOutEnd"))):
        want = (fr[names[0]], fr[names[1]])
        if abs(mine[0] - want[0]) > 0.001 or abs(mine[1] - want[1]) > 0.001:
            print(f"  {label} frames: ui.rs {mine} vs scene {want}"); bad += 1
    check_keys(name, got[0], xkeys)

print("differences:", bad)
sys.exit(1 if bad else 0)