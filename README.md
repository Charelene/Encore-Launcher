# Encore Launcher

One launcher for the Forza games served by the FH2MP service. Written in Rust.

## Layout

- `reference/fh2mp-launcher/launcher/`: the FH2MP player launcher (Python, PySide6) as it stands in the FH2MP repository at commit `08c1b25` (launcher tree last changed in `e2afdcc`, launcher 1.4.1). It is the source to port from. It is not built or run from here; FH2MP still builds its releases from its own copy.
- `assets-xb1/` (not in git): files unpacked from console software. Nothing from a console package is ever committed.
- `scratch/` (not in git): working files and downloaded tools.
