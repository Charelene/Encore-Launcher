# Audit: the dashboard's avatar editor against avedit

Run `audit` (pictures and sounds per scene) and `verify-scenes` (the transition tables), built from
`tools/audit.rs` and `tools/verify_scenes.rs`, after a change; both are reproducible from the dump on this PC.

- **art / sounds**: every `.xur` in the editor's MEDIA is dumped with Encore's `xurdump` and mined for the
  pictures it draws and the sounds it plays; `src/` is scanned for the names it uses (literally or through a
  `format!` pattern) and the difference is printed.
- **transitions**: the tables in `src/avedit/ui.rs` are compared key by key with the scene dumps.
- **behaviour**: read out of the decompilation in `ghidra/export/ae` (the XUI engine is statically linked into
  `AvatarEditor.xex`, so its parsers, easing and class overrides are all in that export).

## Verified against the console's own files

| area | source |
|---|---|
| layout of every screen (grid slots, headers, handles, dialogs, body-size rails, intro panel, legend row) | the scenes' `Position`/`Width` values |
| transition frame ranges, offsets, depths, opacities, easing flags | each scene's `items` timeline, machine-checked |
| text sizes | `PointSize` x 4/3 (points at 96 dpi) x scnMain's 0.88 |
| drop shadows | 15,15,15 at 128/255, one pixel (196 for the page number) |
| items, colours, faces, body-size steps, categories | the asset pack's records and the editor's tables |
| music, shuffled tracks, button/item/size sounds | the scenes' sound timelines and EditorBG |
| manifest reading/writing, outfit storage and its messages | the editor's accessors and the XUIS strings |
| avatar shading, skeleton, animations | the Xenos shaders, XAM's skeleton, the pack's clips |

## Gaps the audit names

### Art a scene draws that avedit never draws

| scene | picture | what it is |
|---|---|---|
| EditorBG | `rainbow_blur.png` | `scnRainbowBlur` (Show=false in the scene) |
| EditorSkin | `editor_mainUiShadow.png` | the tile shadows in GridMain (`shadow1..4`, 180 x 36 nine-grid at y 619) |
| EditorSkin | `border_nofill_fadeout.png` | the fade over the neighbouring pages' tiles |
| EditorSkin | `main_preview_panel.png`, `sub_preview_panel.png`, `icon_innershadow.png`, `new1.png`, `new2.png` | item preview panels and the "new" badge |
| AvatarRotateHandle | `neutralhandle`/`hoverhandle`/`grabbedhandle.png`, `*handleglow.png`, `trigger_glow.png` | the rotate bar's handle states |
| PageTurnHandle, PageScrollHandleLeft/Right, EditorHandleLeft/Right/LeftTall/RightTall, EditorHandleBack | `handle_track_arrow`, `handle_track_horizontal_left`, `page_turn_handle_left/right`, glow and handle art | the page-turn and scroll handles with their grab/hover states |
| HeightWidthHandle | `approachhandleglow`, `neutralhandleglow` | the body-size slider's handle glow |
| NoAwards | `dialog_bg.png`, `editor_mainUiShadow.png` | the awards screen (never reached: only the introduction is shown) |
| PreviewTexture | `CornerMask.png` | the gamer-picture capture mask (Live) |
| AssetRefresh | `Cat.png`, `Clothing1..4`, `ClothingBackground/ForegroundV2` | the "loading items" screen (Live) |
| Photobooth | `camera_back.png`, `dialog_bg.png`, `legend_DPad/LB/LThumbstick` | the gamer-picture booth (Live) |

### Sounds a scene plays that avedit never plays

| sound | where |
|---|---|
| `up_a_menu_in_the_hierarchy` | every grid scene's Out transitions; avedit plays only `down_a_menu` on the way in |
| `left_or_right_arrows_move_between_screens` (the older of the two) | the first page turn of a session in the grid scenes |
| `handle_grab`, `handle_release`, `backHandlePress` | the scroll/turn handles |
| `Mirror_In`, `Mirror_Out` | EditorBG's `sfxCameraOn`/`sfxCameraOff`, UI sounds 3 and 4 of `0x920b9f18` (its array runs sfxEmote 0 .. sfxFootstepsMore 8), played by `0x920f2340` (the handler with `sfx/sfxCameraZoom`) on entering and leaving screen 0x32 - not by the mirror, whose code plays nothing |
| `progress_meter` | the saving spinner |

### Behaviour read out of the decompilation but not implemented

- **The start screen's avatars are live models** (`scnAvatar`, `AvatarRenderSceneOverride`): they run on, stand, idle,
  float when focused, run off and cross on a page turn and celebrate when picked (`0x920b0660`); avedit draws the
  lineup - XAM's random avatars, twenty pages - as still pictures.
- **Easing is approximate**: XUI has a 13-curve library (`FUN_92174808`) wrapped by an in/out/in-out driver
  (`FUN_92174b28`); avedit uses smoothstep for keys the scenes mark `ease`.
- **The XUI class overrides** (`AvatarAButtonOverride`, `AvatarHeightWidthButtonOverride`,
  `AvatarRotateSceneContainerOverride`, `AvatarSelection*Override`) still lay out in code; the legend row and the
  rotate bar are now read from their scenes, the rest are not.
- **Live-only screens** (store, gamer picture, awards contents) stop at the signed-out message, which is what an
  offline console shows; their scenes (`EditorMarketplace`, `Photobooth`, `AssetRefresh`, `NoAwards`) are
  unimplemented.

### Not attainable

- Glyph rasterisation: the dashboard rasterises fonts at run time (there is no atlas to extract - the only
  `AllFonts.png` in the dump is the closed-caption preview sheet).
- Pixel parity with Xenos (fp10/fp16 shader precision, EDRAM, MSAA resolve, its filtering).
- Audio mix parity (the console's DSP voice management).

## Order of work

1. Done: the mirror (`scnMirror` slides in on My Style only, screen 0x16 - `FUN_920ef800`; projected by its XuiPerspectiveScene; the reflection is the avatar drawn again through `reflection()` inside the stencil figure - `FUN_920ef920`).
2. The starter lineup: done - XAM's generator (`src/random.rs`), the pages, the label, the sounds and the music; the live models remain.
3. The page-turn and scroll handles with their grab/hover states, and `handle_grab/release`.
4. `up_a_menu` on the way back; the older arrow sound on a session's first turn.
5. `border_nofill_fadeout` over the neighbouring pages; the tile shadows; the preview panels.
6. The easing curve, one byte of the `KEYD` key record.
