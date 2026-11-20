//! The per-car numbers AvatarDriver.dll needs, and FH3's female animation pack. A port of avd/cars.go with
//! avd/roof.go's head-room grid and avd/interior.go.
//!
//! FH2 has one (male) in-car animation set per car (media/cars/<car>.zip scene/Drivers/default/); FH3 adds a female
//! set (scene/Drivers/female/). As FH2-BodyTypeTwo's port/anims.py found, FH3's default set puts the seat and wheel
//! where FH2's does, so FH3's female set fits FH2's interior; an FH2 car FH3 lacks borrows the female set of a car
//! whose seat and wheel sit within 5 mm of its own (Body Type Two's rule), and cars with neither (or every car,
//! without FH3) keep FH2's own set on the Stig's rig. The pack holds each distinct set once, in a folder named after
//! its content hash (the same names as Body Type Two's pack). Per set (FH3 rig) or per car (Stig rig): the seat moved
//! forward until both wrists are within 97% of the arm's reach in the idle, up to 5 cm further where that saves arm
//! stretch (1 cm of seat for 2% of stretch) while the head keeps 1 cm of room, the smallest arm stretch (1% steps,
//! at most x1.45) that keeps the full steering sweep within reach, and the highest seat from +6 cm down to -8 cm at
//! which the head keeps 1 cm under the headliner of every car using it.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use sha1::{Digest, Sha1};

use crate::anim::{Anim, animation_of};
use crate::avatar::head_mask;
use crate::granny::Gr2;
use crate::math::{M4, V3, gmax, gmin, pos};
use crate::model::EModel;
use crate::rig::RigBuild;
use crate::{Games, zipr};

pub const TWIN_MM: f64 = 5.0;
pub const MAX_ARM_K: f64 = 1.45;
pub const MAX_DROP: f64 = 0.08;
pub const REACH: f64 = 0.97;
pub const SEAT_SPARE: f64 = 0.05;
/// The seat raised up to 6 cm where the roof allows (user, 2026-11-19: "put the bloke a bit higher").
pub const SEAT_RAISE: f64 = 0.06;
/// 1 cm of extra seat travel weighs as 2% of arm stretch.
pub const SEAT_COST: f64 = 2.0;

/// The car's interior (scene/Interior/**.modelbin, cockpit LOD meshes), in the space the driver animations pose
/// the driver in.
pub struct Interior {
    pub p: Vec<V3>,
    pub tris: Vec<[usize; 3]>,
}

pub fn load_interior(car_zip: &Path) -> Result<Interior, String> {
    let mut z = zipr::Zip::open(car_zip)?;
    let mut inn = Interior {
        p: Vec::new(),
        tris: Vec::new(),
    };
    for (i, name) in z.names().into_iter().enumerate() {
        let n = name.replace('\\', "/").to_lowercase();
        if !n.starts_with("scene/interior/") || !n.ends_with(".modelbin") || n.contains("interiorwindows") || n.contains("interiorlod") {
            continue;
        }
        let raw = z.read_index(i)?;
        let Ok(e) = EModel::load(&raw) else { continue };
        for m in &e.meshes {
            if m.material < 0 || m.lod_mask & 1 == 0 || m.name.eq_ignore_ascii_case("Shadow") {
                continue;
            }
            let Ok(g) = e.geo(m) else { continue };
            let base = inn.p.len();
            inn.p.extend_from_slice(&g.p);
            for t in &g.tris {
                inn.tris.push([base + t[0] as usize, base + t[1] as usize, base + t[2] as usize]);
            }
        }
    }
    Ok(inn)
}

/// Interior triangles facing up or down lying wholly above a height, in a 5 cm grid over x and z.
pub struct RoofGrid {
    p: Vec<V3>,
    tris: Vec<[usize; 3]>,
    cell: f64,
    m: HashMap<(i64, i64), Vec<usize>>,
}

impl RoofGrid {
    pub fn new(inn: &Interior, min_y: f64) -> RoofGrid {
        let mut g = RoofGrid {
            p: inn.p.clone(),
            tris: Vec::new(),
            cell: 0.05,
            m: HashMap::new(),
        };
        for t in &inn.tris {
            let (a, b, c) = (inn.p[t[0]], inn.p[t[1]], inn.p[t[2]]);
            let n = (b - a).cross(c - a).norm();
            if gmin(a[1], gmin(b[1], c[1])) < min_y || n[1].abs() < 0.5 {
                continue;
            }
            let k = g.tris.len();
            g.tris.push(*t);
            let (x0, x1) = (gmin(a[0], gmin(b[0], c[0])), gmax(a[0], gmax(b[0], c[0])));
            let (z0, z1) = (gmin(a[2], gmin(b[2], c[2])), gmax(a[2], gmax(b[2], c[2])));
            for x in (x0 / g.cell).floor() as i64..=(x1 / g.cell).floor() as i64 {
                for z in (z0 / g.cell).floor() as i64..=(z1 / g.cell).floor() as i64 {
                    g.m.entry((x, z)).or_default().push(k);
                }
            }
        }
        g
    }

    /// The lowest surface height at (x, z), or +Inf.
    fn above(&self, x: f64, z: f64) -> f64 {
        let mut best = f64::INFINITY;
        let Some(list) = self.m.get(&((x / self.cell).floor() as i64, (z / self.cell).floor() as i64)) else {
            return best;
        };
        for &k in list {
            let t = self.tris[k];
            let (a, b, c) = (self.p[t[0]], self.p[t[1]], self.p[t[2]]);
            let den = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
            if den.abs() < 1e-12 {
                continue;
            }
            let l0 = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / den;
            let l1 = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / den;
            let l2 = 1.0 - l0 - l1;
            if l0 < 0.0 || l1 < 0.0 || l2 < 0.0 {
                continue;
            }
            best = gmin(best, l0 * a[1] + l1 * b[1] + l2 * c[1]);
        }
        best
    }

    pub fn clearance(&self, pts: &[V3]) -> f64 {
        let mut best = f64::INFINITY;
        for p in pts {
            let y = self.above(p[0], p[2]);
            if y != f64::INFINITY {
                best = gmin(best, y - p[1]);
            }
        }
        best
    }
}

/// The smallest gap between the avatar's head (head, hair, headwear parts) and the headliner above it. Only the
/// head parts are skinned: the result is the same as avd's, which skinned every part and kept these.
pub fn head_clear(rb: &RigBuild, w: &[M4], seat: V3, arm_k: f64, grid: &RoofGrid) -> f64 {
    let fo = rb.frame(w, seat, arm_k);
    let mut pts = Vec::new();
    rb.skin_parts(&fo.world, |k| head_mask(rb.av.parts[k].mask), &mut pts);
    grid.clearance(&pts)
}

/// fitCar: seat and arm stretch for one animation set on one rig, the seat lowered by dy.
pub fn fit_car(rb: &RigBuild, idle: &Anim, turn: &Anim, dy: f64, room_ok: Option<&dyn Fn(V3, f64) -> bool>) -> (V3, f64, f64) {
    let wi = rb.gr.world(Some(idle), 0.0);
    let mut dz0 = 0.30;
    let mut dz = 0.0;
    while dz <= 0.30001 {
        let fo = rb.frame(&wi, V3::new(0.0, dy, dz), 1.0);
        if fo.reach[0] <= REACH * fo.arm_len[0] && fo.reach[1] <= REACH * fo.arm_len[1] {
            dz0 = dz;
            break;
        }
        dz += 0.005;
    }
    let mut sweep = vec![wi];
    for k in 0..=8 {
        sweep.push(rb.gr.world(Some(turn), turn.duration * k as f64 / 8.0));
    }
    let gap = |s: V3, k: f64| {
        let mut worst = 0.0;
        for w in &sweep {
            let fo = rb.frame(w, s, k);
            for side in 0..2 {
                worst = gmax(worst, fo.reach[side] - REACH * fo.arm_len[side]);
            }
        }
        worst
    };
    let arm_for = |s: V3| {
        let mut k = 1.0;
        while k < MAX_ARM_K {
            if gap(s, k) <= 0.0 {
                break;
            }
            k += 0.01;
        }
        (gmin(k, MAX_ARM_K) * 100.0).round() / 100.0
    };
    let mut best = f64::INFINITY;
    let (mut seat, mut arm_k) = (V3::ZERO, 0.0);
    let mut dz = dz0;
    while dz <= gmin(0.30, dz0 + SEAT_SPARE) + 1e-9 {
        let s = V3::new(0.0, dy, (dz * 1000.0).round() / 1000.0);
        let k = arm_for(s);
        if dz > dz0 {
            if let Some(ok) = room_ok {
                if !ok(s, k) {
                    break;
                }
            }
        }
        let cost = (k - 1.0) + SEAT_COST * (dz - dz0);
        if cost < best - 1e-9 {
            best = cost;
            seat = s;
            arm_k = k;
        }
        dz += 0.005;
    }
    (seat, arm_k, gmax(0.0, gap(seat, arm_k)))
}

#[derive(Clone, Debug, Default)]
pub struct CarRow {
    /// FH2 file name (as in media/cars).
    pub car: String,
    /// Pack folder, "" = the Stig rig with FH2's own set.
    pub set: String,
    /// The car whose female set it uses.
    pub from: String,
    pub seat: V3,
    pub arm_k: f64,
    /// Head room after the seat move (NaN: no interior roof found), and before.
    pub clear: f64,
    pub need: f64,
    /// The worst wrist gap left in the steering sweep (m).
    pub short: f64,
    pub err: String,
    seat_w: [V3; 2],
    head_y: f64,
    female: Option<std::sync::Arc<HashMap<String, Vec<u8>>>>,
}

pub struct CarTable {
    pub rows: Vec<CarRow>,
    /// Pack folder -> files.
    pub sets: HashMap<String, std::sync::Arc<HashMap<String, Vec<u8>>>>,
}

/// Every .gr2 of a car zip's scene/Drivers/<folder>/ by file name.
fn anim_set(zip: &Path, folder: &str) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut z = zipr::Zip::open(zip)?;
    let pre = format!("scene/drivers/{folder}/");
    let mut out = HashMap::new();
    for (i, name) in z.names().into_iter().enumerate() {
        let n = name.replace('\\', "/").to_lowercase();
        if !n.starts_with(&pre) || !n.ends_with(".gr2") {
            continue;
        }
        let data = z.read_index(i)?;
        let base = match name.rfind('/') {
            Some(k) => name[k + 1..].to_string(),
            None => name.clone(),
        };
        out.insert(base, data);
    }
    if out.is_empty() {
        return Err(format!("no {folder} set"));
    }
    Ok(out)
}

fn set_hash(files: &HashMap<String, Vec<u8>>) -> String {
    let mut names: Vec<&String> = files.keys().collect();
    names.sort();
    let mut h = Sha1::new();
    for n in names {
        h.update(n.as_bytes());
        h.update(&files[n]);
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("s{hex}")[..11].to_string()
}

pub fn anim_of(raw: &[u8]) -> Result<Anim, String> {
    animation_of(&Gr2::open(raw)?.root())
}

/// The FH2 cars (media/cars/*.zip but _*), sorted by file name as Go's os.ReadDir gives them.
pub fn fh2_cars(g: &Games) -> Result<Vec<String>, String> {
    let dir = g.fh2_cars();
    let mut v: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.to_lowercase().ends_with(".zip") && !n.starts_with('_'))
        .map(|n| n[..n.len() - 4].to_string())
        .collect();
    v.sort();
    Ok(v)
}

/// Runs f over 0..n on every core.
pub fn par_for(n: usize, f: impl Fn(usize) + Sync) {
    let next = AtomicUsize::new(0);
    let threads = crate::workers().min(n.max(1));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    f(i);
                }
            });
        }
    });
}

struct CarAnims {
    fh3: bool,
    idle: std::sync::Arc<Anim>,
    turn: std::sync::Arc<Anim>,
    grid: Option<RoofGrid>,
}

pub type Progress<'a> = &'a (dyn Fn(&str, usize, usize) + Sync);

pub fn build_car_table(g: &Games, rf: Option<&RigBuild>, rs: &RigBuild, only: &[String], progress: Progress) -> Result<CarTable, String> {
    let mut names = fh2_cars(g)?;
    if !only.is_empty() {
        names.retain(|c| only.iter().any(|o| o.eq_ignore_ascii_case(c)));
    }
    let fh2_cars = g.fh2_cars();
    let fh3_cars: Option<PathBuf> = if rf.is_some() { g.fh3_cars() } else { None };
    let rows: Vec<Mutex<CarRow>> = names
        .iter()
        .map(|c| {
            Mutex::new(CarRow {
                car: c.clone(),
                ..Default::default()
            })
        })
        .collect();
    let (hips_s, wheel_s, head_s) = (rs.gr.index("Hips"), rs.gr.index("boneSteeringWheelSpindle"), rs.gr.index("Head"));
    if hips_s < 0 || wheel_s < 0 || head_s < 0 {
        return Err("Stig rig: no Hips, boneSteeringWheelSpindle or Head".into());
    }
    // pass 1: FH2's seat and wheel, and FH3's own female set
    let done = AtomicUsize::new(0);
    par_for(rows.len(), |i| {
        let mut r = rows[i].lock().unwrap();
        let zp = fh2_cars.join(format!("{}.zip", r.car));
        match zipr::read_member(&zp, "scene/Drivers/default/idle.gr2").map(|raw| anim_of(&raw)) {
            Err(_) => r.err = "no FH2 in-car animations".into(),
            Ok(Err(e)) => r.err = e,
            Ok(Ok(an)) => {
                let w = rs.gr.world(Some(&an), 0.0);
                r.seat_w = [pos(&w[hips_s as usize]), pos(&w[wheel_s as usize])];
                r.head_y = pos(&w[head_s as usize])[1];
                if let Some(dir) = &fh3_cars {
                    if let Ok(fs) = anim_set(&dir.join(format!("{}.zip", r.car)), "female") {
                        if fs.contains_key("idle.gr2") && fs.contains_key("leftRightTurn.gr2") {
                            r.female = Some(std::sync::Arc::new(fs));
                            r.from = r.car.clone();
                        }
                    }
                }
            }
        }
        progress("cars", done.fetch_add(1, Ordering::Relaxed) + 1, 2 * rows.len());
    });
    let mut rows: Vec<CarRow> = rows.into_iter().map(|m| m.into_inner().unwrap()).collect();
    let own: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].female.is_some()).collect();
    for i in 0..rows.len() {
        if !rows[i].err.is_empty() || rows[i].female.is_some() {
            continue;
        }
        let (mut best, mut best_mm) = (None, f64::INFINITY);
        for &o in &own {
            let d = gmax(
                (rows[o].seat_w[0] - rows[i].seat_w[0]).len(),
                (rows[o].seat_w[1] - rows[i].seat_w[1]).len(),
            ) * 1000.0;
            if d < best_mm {
                best = Some(o);
                best_mm = d;
            }
        }
        if let Some(o) = best {
            if best_mm <= TWIN_MM {
                rows[i].female = rows[o].female.clone();
                rows[i].from = rows[o].car.clone();
            }
        }
    }
    let mut sets: HashMap<String, std::sync::Arc<HashMap<String, Vec<u8>>>> = HashMap::new();
    for r in rows.iter_mut() {
        if let Some(f) = &r.female {
            r.set = set_hash(f);
            sets.insert(r.set.clone(), f.clone());
        }
    }
    // pass 2: the car's animations and headliner
    let mut set_anims: HashMap<String, (std::sync::Arc<Anim>, std::sync::Arc<Anim>)> = HashMap::new();
    {
        let keys: Vec<&String> = sets.keys().collect();
        let out: Vec<Mutex<Option<(std::sync::Arc<Anim>, std::sync::Arc<Anim>)>>> = keys.iter().map(|_| Mutex::new(None)).collect();
        par_for(keys.len(), |i| {
            let files = &sets[keys[i]];
            if let (Ok(a), Ok(b)) = (anim_of(&files["idle.gr2"]), anim_of(&files["leftRightTurn.gr2"])) {
                *out[i].lock().unwrap() = Some((std::sync::Arc::new(a), std::sync::Arc::new(b)));
            }
        });
        for (k, o) in keys.into_iter().zip(out) {
            if let Some(v) = o.into_inner().unwrap() {
                set_anims.insert(k.clone(), v);
            }
        }
    }
    let ca: Vec<Mutex<Option<CarAnims>>> = rows.iter().map(|_| Mutex::new(None)).collect();
    let errs: Vec<Mutex<String>> = rows.iter().map(|r| Mutex::new(r.err.clone())).collect();
    let n = rows.len();
    par_for(n, |i| {
        let r = &rows[i];
        if !r.err.is_empty() {
            progress("cars", done.fetch_add(1, Ordering::Relaxed) + 1, 2 * n);
            return;
        }
        let zp = fh2_cars.join(format!("{}.zip", r.car));
        let c = if !r.set.is_empty() {
            match set_anims.get(&r.set) {
                Some((a, b)) => Some(CarAnims {
                    fh3: true,
                    idle: a.clone(),
                    turn: b.clone(),
                    grid: None,
                }),
                None => {
                    *errs[i].lock().unwrap() = "FH3 female set unreadable".into();
                    None
                }
            }
        } else {
            let raw1 = zipr::read_member(&zp, "scene/Drivers/default/idle.gr2");
            let raw2 = zipr::read_member(&zp, "scene/Drivers/default/leftRightTurn.gr2");
            match (raw1, raw2) {
                (Ok(a), Ok(b)) => match (anim_of(&a), anim_of(&b)) {
                    (Ok(a), Ok(b)) => Some(CarAnims {
                        fh3: false,
                        idle: std::sync::Arc::new(a),
                        turn: std::sync::Arc::new(b),
                        grid: None,
                    }),
                    _ => {
                        *errs[i].lock().unwrap() = "FH2 animations unreadable".into();
                        None
                    }
                },
                _ => {
                    *errs[i].lock().unwrap() = "no FH2 steering animation".into();
                    None
                }
            }
        };
        if let Some(mut c) = c {
            if let Ok(inn) = load_interior(&zp) {
                if !inn.tris.is_empty() {
                    // as in the spike: surfaces wholly 12 cm above FH2's driver's head bone
                    c.grid = Some(RoofGrid::new(&inn, r.head_y + 0.12));
                }
            }
            *ca[i].lock().unwrap() = Some(c);
        }
        progress("cars", done.fetch_add(1, Ordering::Relaxed) + 1, 2 * n);
    });
    for (r, e) in rows.iter_mut().zip(errs) {
        r.err = e.into_inner().unwrap();
    }
    let ca: Vec<Option<CarAnims>> = ca.into_iter().map(|m| m.into_inner().unwrap()).collect();
    // the groups fitted together: a set's cars, or one Stig-rig car
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut by_set: HashMap<String, usize> = HashMap::new();
    for i in 0..rows.len() {
        if !rows[i].err.is_empty() || ca[i].is_none() {
            continue;
        }
        if rows[i].set.is_empty() {
            groups.push(vec![i]);
            continue;
        }
        let gi = *by_set.entry(rows[i].set.clone()).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[gi].push(i);
    }
    struct Fit {
        seat: V3,
        k: f64,
        short: f64,
        clearance: f64,
    }
    let results: Vec<Mutex<Vec<(usize, V3, f64, f64, f64, f64)>>> = groups.iter().map(|_| Mutex::new(Vec::new())).collect();
    let fitted = AtomicUsize::new(0);
    par_for(groups.len(), |gi| {
        let grp = &groups[gi];
        let c0 = ca[grp[0]].as_ref().unwrap();
        let rb = if c0.fh3 { rf.unwrap() } else { rs };
        let w_idle = rb.gr.world(Some(&c0.idle), 0.0);
        let clear = |seat: V3, k: f64| {
            let mut worst = f64::INFINITY;
            for &r in grp {
                if let Some(gr) = &ca[r].as_ref().unwrap().grid {
                    worst = gmin(worst, head_clear(rb, &w_idle, seat, k, gr));
                }
            }
            worst
        };
        let room = |s: V3, k: f64| clear(s, k) >= 0.01;
        let at = |dy: f64| {
            let (s, k, sh) = fit_car(rb, &c0.idle, &c0.turn, dy, Some(&room));
            Fit {
                seat: s,
                k,
                short: sh,
                clearance: clear(s, k),
            }
        };
        let mut best = at(SEAT_RAISE);
        let need = best.clearance;
        if best.clearance < 0.01 {
            let (mut lo, mut hi) = (-MAX_DROP, SEAT_RAISE);
            let low = at(lo);
            let ok = low.clearance >= 0.01;
            best = low;
            if ok {
                while hi - lo > 0.0051 {
                    let mid = ((lo + hi) / 2.0 / 0.005).round() * 0.005;
                    if mid <= lo || mid >= hi {
                        break;
                    }
                    let f = at(mid);
                    if f.clearance >= 0.01 {
                        lo = mid;
                        best = f;
                    } else {
                        hi = mid;
                    }
                }
            }
        }
        let mut out = Vec::new();
        for &r in grp {
            let mut cl = f64::NAN;
            let mut nd = need;
            if let Some(gr) = &ca[r].as_ref().unwrap().grid {
                cl = head_clear(rb, &w_idle, best.seat, best.k, gr);
                if cl == f64::INFINITY {
                    cl = f64::NAN;
                    nd = f64::NAN;
                }
            }
            out.push((r, best.seat, best.k, best.short, cl, nd));
        }
        *results[gi].lock().unwrap() = out;
        progress("fit", fitted.fetch_add(1, Ordering::Relaxed) + 1, groups.len());
    });
    for res in results {
        for (r, seat, k, short, cl, nd) in res.into_inner().unwrap() {
            let row = &mut rows[r];
            row.seat = seat;
            row.arm_k = k;
            row.short = short;
            row.clear = cl;
            row.need = nd;
        }
    }
    Ok(CarTable { rows, sets })
}

impl CarTable {
    /// The car lines of AvatarDriver.cars (read by the DLL): the rig defaults (median of the cars on each rig), then
    /// "car <car> <set or -> <seat y> <seat z> <arm k>".
    pub fn write_cars(&self, w: &mut String) {
        for kind in ["f", "s"] {
            let (mut ys, mut zs, mut ks) = (Vec::new(), Vec::new(), Vec::new());
            for r in &self.rows {
                if r.err.is_empty() && (!r.set.is_empty()) == (kind == "f") {
                    ys.push(r.seat[1]);
                    zs.push(r.seat[2]);
                    ks.push(r.arm_k);
                }
            }
            if ks.is_empty() {
                continue;
            }
            for v in [&mut ys, &mut zs, &mut ks] {
                v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            }
            let _ = writeln!(
                w,
                "default {kind} {:.3} {:.3} {:.2}",
                ys[ys.len() / 2],
                zs[zs.len() / 2],
                ks[ks.len() / 2]
            );
        }
        for r in &self.rows {
            if !r.err.is_empty() {
                continue;
            }
            let set = if r.set.is_empty() { "-" } else { &r.set };
            let _ = writeln!(w, "car {} {set} {:.3} {:.3} {:.2}", r.car.to_lowercase(), r.seat[1], r.seat[2], r.arm_k);
        }
    }
}
