//! The avatar straight from Encore's avatar editor (encore-avatar): what Encore-AvatarEditor's `avdump driver` writes
//! (avatar.json and the baked partNN.png), made in memory from the editor's own data. A port of avdump's driver_cmd
//! (Encore-AvatarEditor src/main.rs, the same code at encore-avatar fecc91f), which lives in avdump's binary, not in
//! the library: the parts built from the manifest (encore_avatar::avatar::build_with, with the colour variants the
//! editor picked), XAM's skeleton with the manifest's body size applied (skeleton::body_size, pose_scaled, skin_m),
//! each part's surface colour baked into its UV space (bake::bake; the head at twice the size, the neutral face),
//! bone names from the XNA Framework's AvatarBone enumeration (skeleton::NAMES). The JSON text is avdump's to the
//! byte, so the build reads the same numbers either way (`fh2driver export-compare` proves it on files avdump wrote).

use std::collections::HashMap;

use encore_avatar::{avatar, bake, shade, skeleton, toc};

use crate::avatar::{Avatar, JsonAvatar};
use crate::img::Rgba;

/// avdump driver's default texture size (the head's is twice it).
pub const TEX: usize = 512;

pub struct Export {
    /// avatar.json as avdump writes it.
    pub json: String,
    /// partNN.png's pixels by file name.
    pub textures: Vec<(String, Rgba)>,
}

/// The export of the avatar in manifest `m` (1000 bytes) from the pack's table of contents and XAM's skeleton,
/// with `look` the colour variants the editor picked (Look::default() is avdump's).
pub fn export(m: &[u8], t: &toc::Toc, bones: &[skeleton::Bone], look: &avatar::Look, tex: usize) -> Result<Export, String> {
    if m.len() < 0x120 + 32 * 15 {
        return Err("manifest too short".into());
    }
    let (mut parts, _log) = avatar::build_with(m, t, &mut avatar::Cache::default(), look)?;
    let fl = |o: usize| f32::from_bits(u32::from_be_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]]));
    let (width, height) = (fl(4), fl(8));
    let female = u16::from_be_bytes([m[0x124], m[0x125]]) == 1;
    let (scale, root_pos) = skeleton::body_size(width, height, female);
    let rot = vec![[0.0, 0.0, 0.0, 1.0]; bones.len()];
    let dt = vec![[0.0; 3]; bones.len()];
    let bind = skeleton::bind_positions(bones);
    let sized = skeleton::pose_scaled(bones, &rot, &dt, &scale, root_pos);
    let mut names = HashMap::new();
    for i in 0..15 {
        let o = 0x120 + 32 * i;
        if let Some(a) = avatar::stock(t, &m[o..o + 16]) {
            names.entry(a.mask).or_insert(a.name.clone());
        }
    }
    let mut js = String::from("{\n");
    js.push_str(&format!(
        "\"female\": {female},\n\"width\": {width},\n\"height\": {height},\n\"bones\": [\n"
    ));
    for (i, b) in bones.iter().enumerate() {
        let p = sized[i].1;
        js.push_str(&format!(
            "  {{\"name\": \"{}\", \"parent\": {}, \"pos\": [{}, {}, {}]}}{}\n",
            skeleton::NAMES.get(i).copied().unwrap_or("?"),
            b.parent.map(|p| p as i64).unwrap_or(-1),
            p[0],
            p[1],
            p[2],
            if i + 1 < bones.len() { "," } else { "" }
        ));
    }
    js.push_str("],\n\"parts\": [\n");
    let np = parts.len();
    let mut textures = Vec::new();
    for (k, p) in parts.iter_mut().enumerate() {
        for v in p.verts.iter_mut() {
            let (pos, n) = skeleton::skin_m(&bind, &sized, &v.skin, v.pos, v.nrm);
            v.pos = pos;
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
            v.nrm = [n[0] / l, n[1] / l, n[2] / l];
        }
        let size = if p.mask == 1 { tex * 2 } else { tex };
        let b = bake::bake(p, size, size);
        let file = format!("part{k:02}.png");
        textures.push((file.clone(), Rgba { w: b.w, h: b.h, px: b.rgba }));
        let (shader, transparent, shiny) = match &p.mat {
            shade::Mat::Body { transparency, reflect, .. } => (
                if transparency.is_some() { "body_transparent" } else { "body" },
                transparency.is_some(),
                reflect.is_some(),
            ),
            shade::Mat::Head { .. } => ("head", false, false),
        };
        let name = names.get(&p.mask).cloned().unwrap_or_default();
        let f3 = |v: [f32; 3]| format!("[{:.5},{:.5},{:.5}]", v[0], v[1], v[2]);
        let list = |it: Vec<String>| it.join(",");
        js.push_str(&format!(
            "  {{\"name\": \"{}\", \"mask\": {}, \"shader\": \"{shader}\", \"transparent\": {transparent}, \"shiny\": {shiny}, \"texture\": \"{file}\",\n",
            name.replace('"', "'"),
            p.mask
        ));
        js.push_str(&format!("   \"pos\": [{}],\n", list(p.verts.iter().map(|v| f3(v.pos)).collect())));
        js.push_str(&format!("   \"nrm\": [{}],\n", list(p.verts.iter().map(|v| f3(v.nrm)).collect())));
        js.push_str(&format!(
            "   \"uv\": [{}],\n",
            list(
                p.verts
                    .iter()
                    .map(|v| v.uv.first().map(|u| format!("[{:.6},{:.6}]", u[0], u[1])).unwrap_or("[0,0]".into()))
                    .collect()
            )
        ));
        js.push_str(&format!(
            "   \"joints\": [{}],\n",
            list(
                p.verts
                    .iter()
                    .map(|v| format!("[{},{},{},{}]", v.skin[0].0, v.skin[1].0, v.skin[2].0, v.skin[3].0))
                    .collect()
            )
        ));
        js.push_str(&format!(
            "   \"weights\": [{}],\n",
            list(
                p.verts
                    .iter()
                    .map(|v| format!("[{:.4},{:.4},{:.4},{:.4}]", v.skin[0].1, v.skin[1].1, v.skin[2].1, v.skin[3].1))
                    .collect()
            )
        ));
        js.push_str(&format!(
            "   \"tris\": [{}]}}{}\n",
            list(p.tris.iter().map(|t| format!("[{},{},{}]", t[0], t[1], t[2])).collect()),
            if k + 1 < np { "," } else { "" }
        ));
    }
    js.push_str("]\n}\n");
    Ok(Export { json: js, textures })
}

impl Export {
    /// The avatar as the build takes it (read from the JSON text, as avd reads avatar.json).
    pub fn avatar(&self) -> Result<Avatar, String> {
        let j: JsonAvatar = serde_json::from_str(&self.json).map_err(|e| format!("avatar.json: {e}"))?;
        let tex: HashMap<String, Rgba> = self.textures.iter().cloned().collect();
        Avatar::from_export(&j, &tex)
    }
}

/// The export from Encore's editor data (encore_avatar::editor::data::Data holds the pack's table of contents and
/// XAM's skeleton).
pub fn from_editor(data: &encore_avatar::editor::data::Data, m: &[u8], look: &avatar::Look) -> Result<Export, String> {
    export(m, &data.toc, &data.bones, look, TEX)
}
