//! The built package put together the way the game does it, offline (a port of avd/verify.go's check; its renders
//! are not ported): per car the model and driver.gr2 from the built zip (Avatar.zip or AvatarF.zip, as
//! AvatarDriver.cars says), the car's animation sampled on that driver.gr2's skeleton, the mesh bones moved as
//! AvatarDriver.dll moves them (RigBuild::frame, which mod/tests/frame_test.c holds avrig.c to), composites from the
//! patched file's own inverse binds, and the modelbin's own vertices, weights and joints skinned by them; checked
//! against the avatar skinned straight from its export (RigBuild::skin).

use std::collections::HashMap;
use std::path::Path;

use crate::anim::skeleton_of;
use crate::avatar::Avatar;
use crate::cars::anim_of;
use crate::granny::Gr2;
use crate::math::{M4, V3, gmax, inv4, mul4, point};
use crate::model::EModel;
use crate::package::{CAR_LIST, MEDIA_NAME};
use crate::rig::{RigBuild, RigSrc};
use crate::{Games, zipr};

/// The cars avd verify checks by default: two on FH3's female rig with their own sets, one with a twin's, one on
/// the Stig's rig.
pub const CARS: [&str; 4] = ["ACU_IntegraR_01", "LAM_Huracan_15", "MIN_CooperS_65", "AST_DBSTF_08"];

#[derive(Clone, Debug)]
pub struct Fit {
    pub set: String,
    pub seat: V3,
    pub arm_k: f64,
}

pub fn read_car_list(text: &str) -> HashMap<String, Fit> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let fs: Vec<&str> = line.split_whitespace().collect();
        if fs.len() == 6 && fs[0] == "car" {
            let num = |s: &str| s.parse::<f64>().unwrap_or(0.0);
            let set = if fs[2] == "-" { String::new() } else { fs[2].to_string() };
            out.insert(
                fs[1].to_string(),
                Fit {
                    set,
                    seat: V3::new(0.0, num(fs[3]), num(fs[4])),
                    arm_k: num(fs[5]),
                },
            );
        }
    }
    out
}

/// The posed vertices of every LOD0 mesh of a built modelbin, by vertex-buffer row.
fn built_skin(e: &EModel, gr: &crate::anim::Skel, world: &[M4]) -> Result<HashMap<usize, V3>, String> {
    let comp: Vec<M4> = (0..gr.names.len()).map(|i| mul4(&gr.inv_w[i], &world[i])).collect();
    let mut out = HashMap::new();
    for m in &e.meshes {
        if m.material < 0 || m.lod_mask != 2 {
            continue;
        }
        let g = e.geo(m)?;
        for (i, &p) in g.p.iter().enumerate() {
            let mut acc = V3::ZERO;
            let mut tw = 0.0;
            for c in 0..g.j[i].len() {
                if g.w[i][c] <= 0.0 {
                    continue;
                }
                let k = gr.index(&e.bones[g.j[i][c]].name);
                if k < 0 {
                    return Err(format!("mesh bone {} not in driver.gr2", e.bones[g.j[i][c]].name));
                }
                acc = acc + point(&comp[k as usize], p) * g.w[i][c];
                tw += g.w[i][c];
            }
            out.insert(g.pos_row[i], acc * (1.0 / tw));
        }
    }
    Ok(out)
}

pub struct Report {
    pub lines: Vec<String>,
    /// The worst distance between a built vertex and the export's (m), and the worst inverse bind difference.
    pub worst: f64,
    pub worst_bind: f64,
}

/// avd verify: `av` the avatar as exported (as the build took it), `pkg` the built package folder (with the lists
/// beside it), `cars` FH2 car names.
pub fn verify(g: &Games, av: Avatar, pkg: &Path, cars: &[&str]) -> Result<Report, String> {
    let fh2d = g.fh2_drivers();
    let av = av.for_package(&zipr::read_member(fh2d.join("default.zip"), "driver.modelbin")?)?;
    let fits = read_car_list(&std::fs::read_to_string(pkg.join(CAR_LIST)).map_err(|e| format!("{CAR_LIST}: {e}"))?);
    let mut rep = Report {
        lines: Vec::new(),
        worst: 0.0,
        worst_bind: 0.0,
    };
    struct Built<'a> {
        rb: RigBuild<'a>,
        e: EModel,
        gr: crate::anim::Skel,
    }
    let mut models: HashMap<&str, Built> = HashMap::new();
    for kind in ["s", "f"] {
        if kind == "f" && g.fh3.is_none() {
            continue;
        }
        let rb = RigBuild::new(&av, RigSrc::of(kind, g)?)?;
        let name = if kind == "f" { format!("{MEDIA_NAME}F") } else { MEDIA_NAME.to_string() };
        let zp = pkg.join("media").join("drivers").join(format!("{name}.zip"));
        let mut z = zipr::Zip::open(&zp)?;
        let e = EModel::load(&z.read("driver.modelbin")?)?;
        let gr = skeleton_of(&Gr2::open(&z.read("driver.gr2")?)?.root())?;
        if gr.index(&rb.src.mark_to) < 0 {
            return Err(format!("{name}: driver.gr2 has no marker {}", rb.src.mark_to));
        }
        let mut worst: f64 = 0.0;
        for m in &rb.mesh {
            let want = inv4(&m.bind);
            for k in 0..16 {
                worst = gmax(worst, (want[k] - gr.inv_w[m.gran][k]).abs());
            }
        }
        rep.worst_bind = gmax(rep.worst_bind, worst);
        rep.lines.push(format!(
            "{name}.zip: {} meshes, {} modelbin bones, driver.gr2 {} bones; inverse binds as built within {worst:.2e}",
            e.meshes.len(),
            e.bones.len(),
            gr.names.len()
        ));
        models.insert(kind, Built { rb, e, gr });
    }
    for car in cars {
        let fit = fits.get(&car.to_lowercase()).ok_or_else(|| format!("{car} not in {CAR_LIST}"))?;
        let (kind, zip_dir, set) = if fit.set.is_empty() {
            ("s", g.fh2_cars(), "default")
        } else {
            ("f", g.fh3_cars().ok_or("FH3 set without FH3")?, "female")
        };
        let bm = &models[kind];
        let mut src = car.to_string();
        if kind == "f" {
            // a twin's set: a car whose set it is (any: every car of a set has the same files)
            let mut names: Vec<&String> = fits.iter().filter(|(_, f)| f.set == fit.set).map(|(c, _)| c).collect();
            names.sort();
            for c2 in names {
                if zip_dir.join(format!("{c2}.zip")).exists() {
                    src = c2.clone();
                    break;
                }
            }
        }
        for an in ["idle", "leftRightTurn"] {
            let a = anim_of(&zipr::read_member(
                zip_dir.join(format!("{src}.zip")),
                &format!("scene/Drivers/{set}/{an}.gr2"),
            )?)?;
            let t = if an == "leftRightTurn" { a.duration } else { 0.0 };
            let w = bm.gr.world(Some(&a), t);
            let fo = bm.rb.frame(&w, fit.seat, fit.arm_k);
            let got = built_skin(&bm.e, &bm.gr, &fo.world)?;
            let reference = bm.rb.skin(&fo.world);
            let (mut worst, mut sum, mut n, mut unused, mut row) = (0f64, 0f64, 0usize, 0usize, 0usize);
            for part in &reference {
                for v in part {
                    match got.get(&row) {
                        Some(gv) => {
                            let d = (*gv - *v).len();
                            worst = gmax(worst, d);
                            sum += d;
                            n += 1;
                        }
                        None => unused += 1,
                    }
                    row += 1;
                }
            }
            rep.worst = gmax(rep.worst, worst);
            rep.lines.push(format!(
                "{car:<18} {an:<14} rig {kind}: built model vs export mean {:.5} m, worst {worst:.5} m ({unused} unused vertices); wrist reach {:.3}/{:.3} {:.3}/{:.3}",
                sum / n.max(1) as f64,
                fo.reach[0],
                fo.arm_len[0],
                fo.reach[1],
                fo.arm_len[1]
            ));
        }
    }
    Ok(rep)
}
