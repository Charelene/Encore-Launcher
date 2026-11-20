# Encore Avatar Editor (research)

Reverse engineering of the Xbox 360 Avatar Editor (dashboard 2.0.17559) for Encore. This folder holds tools only;
nothing from a console is in it. The findings are written up in the Forza Wiki (Notion).

## avdump

    avdump stfs <package> [<out-dir>]           list an STFS package (CON/LIVE/PIRS), or extract it
    avdump imports <xex> <image> <tables-dir>   XEX import records and exports as TSV, named from Xenia's tables
    avdump toc <AvatarAssetPack.toc> [<dir>]    the stock asset pack's records; with <dir>, every STRB blob as a file
    avdump manifest <file>... [--toc <toc>]     1000-byte avatar manifests, ids resolved against the pack
    avdump strb <file>... [--unpack <dir>]      the blocks of STRB files; LZX blocks unpacked (and written with --unpack)
    avdump mesh <file.strb> [<out.obj>]         the mesh blocks of an asset: sub-meshes, vertex elements, textures, OBJ
    avdump tex <file.strb>... <out-dir>         every mesh and face texture of assets, one PNG per slice
    avdump patch <file.strb>...                 block-4 patches (head morphs, hiding templates): target, drops, vertices
    avdump anim <file.strb>...                  animation blocks: header, track sets, frame sizes
    avdump skeleton <xam.xex.image> [<body>]    XAM's 71-bone skeleton, next to a body mesh's weighted vertex centres
    avdump shaders <image> <out-dir>            every embedded Xenos shader, constant table and microcode disassembled
    avdump render <manifest> <toc> <out.png> [--head] [--only <mask>] [--xam <xam.xex.image> --anim <record> [--frame n]]
                                                a manifest's avatar from the stock pack, textured, patched, optionally
                                                posed; --width / --height override body size, AVDUMP_SPAN fixes the framing
    avdump random <xam.xex.image> <toc> <mask> <count> [<out-dir>]
                                                XAM's random avatars (XamAvatarGetMetadataRandom; mask 1 male,
                                                2 female, 3 either), checked against the generator's rules, with
                                                counts of what they wear; NNN.bin manifests into <out-dir>
    avdump animorder|animraw|animscan|skinpair|dropcheck ...   checks used while decoding (see src/main.rs)

Build from the workspace with `cargo build --release -p encore-avatar` (builds `avdump`, `avedit` and the two checks
below), in the build environment of Encore's README.

## Checks

    verify-scenes [<dump-dir>]                  avedit's transition tables (ui.rs) against xurdump's text dumps of
                                                GridMain, Grid, Grid2x3, HeightAndWidth, Dialog, MessageBox,
                                                Tutorial and Progress: must print "differences: 0" (exit 1 if not)
    audit [<media-dir>] [<xurdump>] [<schema>]  the pictures and sounds each of the editor's scenes uses that
                                                avedit's source never names (dumps every .xur once into xur-all)

Both live in `tools/` and default to the paths on this PC.

## avedit

An avatar editor laid out like the dashboard's: the editor's own scenes (EditorMain, GridMain, Grid2x3,
HeightAndWidth, EditorStart), art, strings, colour palettes, body-size steps and idle animations, read from the
avatar pack (below), with the stock asset pack. The avatar is drawn on the GPU (wgpu) with the avatar shaders' math;
item previews and the starter lineup are rendered on the CPU.

    avedit [--pack <avatar pack folder>] [--avatar <manifest>] [--fonts <folder>]
    avedit --tour <out-dir>        walks through the screens and saves a screenshot of each
    avedit --selftest <out-dir>    checks the manifest rules against the 12 presets, renders previews to PNGs

`--pack` defaults to `ENCORE_AVATAR_DIR`. `--avatar` is the manifest to start from and to write on Save and Exit
(`avatar.bin` in the working folder when not given); without one the editor starts at Choose New Avatar. `--fonts` is
where Segoe UI Semibold (`seguisb.ttf`) is found, Windows' fonts folder by default; without it egui's own face is used.

Mouse (wheel turns pages), keyboard (arrows or WASD, Enter, Esc, Q and E to turn, Tab for an emote) or an Xbox
controller through XInput (D-pad or stick, A, B, LB for an emote, triggers or right stick to turn).

## The avatar pack

Everything the editor reads, in one folder that Encore fetches from the FH2MP mirror (`encore_core::x360::AVATAR`) and
checks against its manifest, as it does the 360 pack. `src/pack.rs` lists its files. Microsoft's files never go in this
repository or in Encore's download. Build it from a 17559 dump with Encore's xurdump:

    xurdump avatar-pack <dump> <out> --toc <AvatarAssetPack.toc> --ffmpeg <ffmpeg> [--modules <dir>]

`<dump>` is the folder `xurdump pack` reads (its `xzp/dash` gives the legend pictures). The modules unpacked by `xurdump
xex` (AvatarEditor, `$flash_xam`, Guide.AvatarMiniCreator) are in `<dump>/all/x` unless `--modules` says otherwise. The
stock asset pack is not in a dashboard dump, so `--toc` names it. The sounds are decoded at pack time (players need no
FFmpeg), and the tables are cut out of XAM's and AvatarEditor.xex's images (`pack::cut`) and checked to read back the
same, so no executable goes in. `<out>` must be a new folder. Two builds from the same files give the same manifest and
zip.

## ppcdis

`tools/ppcdis` (Go) disassembles PowerPC and VMX128 code from a memory image, for the vector code Ghidra cannot
decode (body size): `go build` there, then `ppcdis <image> <base> <start> <end> <ppc_opcode_table_gen.cc>`.

## Ghidra

`tools/ghidra/XexSetup.java` prepares an XEX memory image imported as raw binary (PE sections, a function per
`.pdata` entry, import names). Run it as a `-preScript` with `-loader BinaryLoader -loader-baseAddr <image base>
-processor PowerPC:BE:64:A2ALT-32addr`. Projects live in `ghidra/` (not tracked).

## Credits

- **Velocity** by hetelek (GPL-3.0), https://github.com/hetelek/Velocity: the STFS block and hash-table layout
  `src/stfs.rs` follows.
- **Xenia** by the Xenia project (BSD-3-Clause), https://github.com/xenia-project/xenia: STFS container layout, XEX2
  header structures, and the `xam_table.inc` / `xboxkrnl_table.inc` ordinal names `avdump imports` reads.
- **XEXLoaderWV** by zeroKilo (Apache-2.0), https://github.com/zeroKilo/XEXLoaderWV: how XEX import records and
  `.pdata` are turned into Ghidra functions, which `XexSetup.java` follows.
- **XB360_DASH** by Trinculo54 and **XUIHelper** by SGCSam (GPL-3.0): the XUIZ / XUIS / XUR readers in Encore's
  `xurdump`, used here to unpack the editor's scenes, strings and sounds; `avedit`'s string table reader
  (`src/avedit/data.rs`) follows the XUIS layout XB360_DASH documents, as `xurdump` does.
- **lzxd** by Lonami (MIT OR Apache-2.0), https://github.com/Lonami/lzxd: the LZX decoder `src/strb.rs` unpacks
  mesh, texture and prop blocks with.
- **egui / eframe / egui-wgpu** by Emil Ernerfeldt and contributors (MIT OR Apache-2.0),
  https://github.com/emilk/egui, and **wgpu** by the gfx-rs developers (MIT OR Apache-2.0),
  https://github.com/gfx-rs/wgpu: `avedit`'s window, UI and GPU rendering.
- **cpal** by the RustAudio developers (Apache-2.0), https://github.com/RustAudio/cpal: `avedit`'s sound output.
- **FFmpeg** (LGPL-2.1+), https://ffmpeg.org: `avedit` runs it once to decode the editor's XMA sounds into a cache;
  it is not included here.
- **image** by the image-rs developers (MIT OR Apache-2.0), https://github.com/image-rs/image: reads the editor's
  PNG and JPEG art for `avedit`.
- **Segoe UI** (Microsoft): `avedit` loads it from the Windows fonts folder at run time; it is not included here.
- **Ghidra** (NSA, Apache-2.0) and FH3MP's headless scripts (`ExportIndex.java`, `DecompAll.java`) for the exports.
- **Xenia**'s `src/xenia/gpu/ucode.h` (BSD-3-Clause): the Xenos microcode instruction layouts and opcode names
  `src/xenos.rs` disassembles with.
- **Xenia**'s `src/xenia/cpu/ppc/ppc_opcode_lookup_gen.cc`, `ppc_opcode_table_gen.cc` and `ppc_decode_data.h`
  (BSD-3-Clause): `tools/ppcdis/lookup.go` is generated from the lookup table, and the VMX128 operand fields follow
  the decode data.
