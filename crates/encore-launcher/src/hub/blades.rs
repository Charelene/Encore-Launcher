//! The Encore theme's Home (canvas board 14, "Encore theme: Home (the FH2MP Guide's flat blades)"): the hub's four pages as the FH2MP
//! Guide's blades side by side under its page header, the open one 768 wide (its label 96, its list 672) and 500 high, the others 64 by
//! 452 with only their label on its side; LB / RB, left and right open the next blade, up and down walk its rows under the accent's bar.
//! The rows are the pages' own tiles, so a row does what its tile does (dash.rs act); Home also has Game Details after Play Game (the
//! 360's X), as Home's panel. Widths and heights glide over 0.3 s and the bar over 0.14 s on the canvas's cubic-bezier(.1, .9, .2, 1).
//! Blade changes play the Guide's `BladeSwitch_1`-`4`, rows the HUD's `btn_Focus` / `btn_selectG` (hud.rs).

use super::{Dir, Hub, Item};
use crate::art::{R, Surface, r};
use crate::encore::{self, HUB_FRAME, Lead, Row, WHITE};
use crate::guideui::Tween;
use crate::theme::Theme;

const STRIP_TOP: f32 = 96.0;
const STRIP_H: f32 = 500.0;
const OPEN: (f32, f32) = (768.0, 500.0);
const SHUT: (f32, f32) = (64.0, 452.0);
const LABEL_OPEN: f32 = 96.0;
const LIST_W: f32 = 672.0;
const ROW_H: f32 = 66.0;
const BLADE_SECS: f32 = 0.3;
const BAR_SECS: f32 = 0.14;
/// Where the legend starts: 27 in from the frame, its line 10 under the strip with the 19 px line box centred on it.
pub const LEGEND: (f32, f32) = (HUB_FRAME.x + 27.0, STRIP_TOP + STRIP_H + 10.0 + 13.0);

/// The blades' own state beside the hub's focus.
#[derive(Default)]
pub struct Blades {
    /// The row each blade's focus is on: the Guide's blades keep theirs.
    rows: Vec<usize>,
    w: Vec<Tween>,
    h: Vec<Tween>,
    bar: Vec<Tween>,
    now: f64,
}

impl Blades {
    pub fn new(n: usize) -> Blades {
        let mut b = Blades {
            rows: vec![0; n],
            w: vec![Tween::default(); n],
            h: vec![Tween::default(); n],
            bar: vec![Tween::default(); n],
            now: 0.0,
        };
        b.snap(0);
        b
    }

    /// Blade `open` open, settled.
    fn snap(&mut self, open: usize) {
        for i in 0..self.w.len() {
            let (w, h) = if i == open { OPEN } else { SHUT };
            self.w[i].set(w);
            self.h[i].set(h);
            self.bar[i].set(self.rows[i] as f32 * ROW_H);
        }
    }

    fn moving(&self) -> bool {
        let busy = |t: &Tween| (t.value(self.now) - t.value(self.now + 10.0)).abs() > 1e-3;
        self.w.iter().chain(&self.h).chain(&self.bar).any(busy)
    }
}

/// A row's icon (Material Icons, the boards' symbols) by its tile.
fn icon(id: Option<&str>) -> u32 {
    match id {
        Some("play") => 0xea28,        // sports_esports
        None => 0xe88e,                // info: Game Details
        Some("lobbies") => 0xe153,     // flag
        Some("news") => 0xef49,        // campaign
        Some("friends") => 0xe7fd,     // person
        Some("party") => 0xf233,       // groups
        Some("messages") => 0xe158,    // mail
        Some("mygames") => 0xe5c3,     // apps
        Some("browse") => 0xea12,      // storefront
        Some("search") => 0xe8b6,      // search
        Some("profile") => 0xe853,     // account_circle
        Some("preferences") => 0xe40a, // palette
        Some("system") => 0xe8b8,      // settings
        Some("exit") => 0xe8ac,        // power_settings_new
        Some(_) => 0xe5cc,             // chevron_right
    }
}

impl Hub {
    /// Blade `p`'s rows: its page's tiles in order, and on Home Game Details (Home's panel) after Play Game.
    pub fn blade_rows(&self, p: usize) -> Vec<Item> {
        let n = self.pages[p].tiles.len();
        let mut v: Vec<Item> = (0..n).map(|i| Item::Tile(p, i)).collect();
        if p == 0 && self.pages[0].panel {
            v.insert(1.min(n), Item::Panel(0));
        }
        v
    }

    fn blade_now(&self) -> f64 {
        self.blades.now
    }

    /// The row `it` is on its blade.
    fn blade_row(&self, it: Item) -> Option<usize> {
        self.blade_rows(it.page()).iter().position(|x| *x == it)
    }

    /// The focus to `to` (a row of any blade): its blade opens, the bar slides to it, with the blade's or the row's sound. A blade's label
    /// (Item::Twist) never takes the focus: it is clicked (`open_blade`).
    pub(super) fn blade_focus(&mut self, to: Item) {
        let Some(row) = self.blade_row(to) else { return };
        if to == self.focus {
            return;
        }
        let (from, p) = (self.focus.page(), to.page());
        let now = self.blade_now();
        self.blades.rows[p] = row;
        self.blades.bar[p].go(row as f32 * ROW_H, now, BAR_SECS);
        if from != p {
            for i in 0..self.pages.len() {
                let (w, h) = if i == p { OPEN } else { SHUT };
                self.blades.w[i].go(w, now, BLADE_SECS);
                self.blades.h[i].go(h, now, BLADE_SECS);
            }
            self.sounds.push(format!("hud/BladeSwitch_{}", p % 4 + 1));
        } else {
            self.sounds.push(
                if self.enabled(to) {
                    crate::hud::FOCUS
                } else {
                    crate::hud::INACTIVE_FOCUS
                }
                .into(),
            );
        }
        self.focus = to;
    }

    /// Blade `p` opened on the row it was left on.
    pub fn open_blade(&mut self, p: usize) {
        if p < self.pages.len() && p != self.focus.page() {
            let rows = self.blade_rows(p);
            let row = self.blades.rows[p].min(rows.len().saturating_sub(1));
            self.blade_focus(rows[row]);
        }
    }

    /// Up and down walk the blade's rows (stopping at its ends, as the Guide's lists do); left and right open the blade beside it.
    pub(super) fn blade_go(&mut self, dir: Dir) {
        let p = self.focus.page();
        match dir {
            Dir::Left => self.open_blade(p.wrapping_sub(1)),
            Dir::Right => self.open_blade(p + 1),
            Dir::Up | Dir::Down => {
                let rows = self.blade_rows(p);
                let at = self.blade_row(self.focus).unwrap_or(0);
                let to = if dir == Dir::Up {
                    at.checked_sub(1)
                } else {
                    (at + 1 < rows.len()).then_some(at + 1)
                };
                if let Some(i) = to {
                    self.blade_focus(rows[i]);
                }
            }
        }
    }

    /// A on the focused row: an enabled one does what its tile does at once (the Guide has no press to wait for); a greyed one answers
    /// with its sound.
    pub(super) fn blade_press(&mut self) {
        let it = self.focus;
        if self.enabled(it) {
            self.sounds.push(crate::hud::SELECT.into());
            self.activated = Some(it);
        } else {
            self.sounds.push(crate::hud::INACTIVE_SELECT.into());
        }
    }

    /// Starts on `it`'s blade, settled.
    pub(super) fn blade_start(&mut self, it: Item) {
        if let Some(row) = self.blade_row(it) {
            self.blades.rows[it.page()] = row;
            self.focus = it;
        }
        self.blades.snap(self.focus.page());
    }

    pub(super) fn blade_tick(&mut self, dt: f32) -> bool {
        self.blades.now += dt as f64;
        let intro = self.intro.tick(dt);
        self.blades.moving() || intro
    }

    /// Blade `p`'s box now: (x, y, w, h), the blades laid side by side from the frame's left and centred down the strip.
    fn blade_box(&self, p: usize) -> R {
        let now = self.blade_now();
        let x = HUB_FRAME.x + (0..p).map(|i| self.blades.w[i].value(now)).sum::<f32>();
        let (w, h) = (self.blades.w[p].value(now), self.blades.h[p].value(now));
        r(x, STRIP_TOP + (STRIP_H - h) / 2.0, w, h)
    }

    fn label_w(&self, p: usize) -> f32 {
        if p == self.focus.page() { LABEL_OPEN } else { SHUT.0 }
    }

    /// What is under (x, y): a row of the open blade, or a blade's label (Item::Twist, to click open).
    pub(super) fn blade_hit(&self, x: f32, y: f32) -> Option<Item> {
        for p in 0..self.pages.len() {
            let b = self.blade_box(p);
            if !b.contains(x, y) {
                continue;
            }
            let lw = self.label_w(p);
            if x < b.x + lw || p != self.focus.page() {
                return Some(Item::Twist(p));
            }
            let i = ((y - b.y) / ROW_H).floor() as usize;
            return self.blade_rows(p).get(i).copied();
        }
        None
    }

    /// The legend: A, X for Game Details on Home, Y for Friends, and LB RB to switch blades.
    pub(super) fn blade_legend(&self) -> Vec<(&'static str, &'static str)> {
        let mut v = vec![("Legend_A.png", "button-select")];
        if self.focus.page() == 0 {
            v.push(("Legend_X.png", "button-game-details"));
        }
        v.push(("Legend_Y.png", "tile-friends"));
        v.push(("Legend_LBRB", "button-switch"));
        v
    }

    /// Draws board 14: the header (Encore, the player's picture, the clock) and the blades; not the backdrop or the legend. `value`: the
    /// words on a row's right (the game's name on Play Game, players online on Game Details, the counts on Friends and Messages).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_blades(
        &self,
        s: &Surface,
        th: &Theme,
        tr: &dyn Fn(&str) -> String,
        gamerpic: u32,
        value: &dyn Fn(Item) -> String,
        layer: (f32, f32),
    ) {
        let (arrive, _) = self.intro.now();
        let op = arrive * layer.1;
        if op <= 0.0 {
            return;
        }
        let zs = s.zoomed(layer.0);
        let s = &zs;
        let g = &th.guide;
        encore::header(s, HUB_FRAME, "Encore", 456.0, &crate::art::player_picture(gamerpic), op);
        let now = self.blade_now();
        let open = self.focus.page();
        for (p, pg) in self.pages.iter().enumerate() {
            let b = self.blade_box(p);
            let on = p == open;
            let lw = self.label_w(p).min(b.w);
            s.fill(r(b.x, b.y, lw, b.h), if on { g.n.raised } else { g.n.tab }, op);
            let name = tr(&pg.name.replace("page-", "blade-"));
            encore::vertical(s, 26.0, b.x + lw / 2.0, b.y + 24.0, if on { WHITE } else { g.n.tab_text }, &name, op);
            if b.w <= lw {
                continue;
            }
            // the list, cut by the blade as it opens and closes
            let list = r(b.x + lw, b.y, LIST_W, b.h);
            let clip = s.p.clip_rect().intersect(s.rect(r(b.x + lw, b.y, b.w - lw, b.h)));
            let cs = Surface {
                p: s.p.with_clip_rect(clip),
                origin: s.origin,
                s: s.s,
                art: s.art,
                ctx: s.ctx.clone(),
            };
            cs.fill(list, g.n.panel, op);
            let focus_row = self.blades.rows[p];
            if on {
                encore::bar(&cs, g, r(list.x, list.y + self.blades.bar[p].value(now), list.w, ROW_H), op);
            }
            for (i, it) in self.blade_rows(p).into_iter().enumerate() {
                let label = match it {
                    Item::Tile(_, t) => tr(pg.tiles[t].label),
                    _ => tr("button-game-details"),
                };
                let v = value(it);
                let row = Row {
                    label: &label,
                    value: &v,
                    lead: Lead::None,
                    trail: Some(icon(self.tile_id(it))),
                    // the icon is the row's text colour on board 14
                    trail_c: Some(if self.enabled(it) { WHITE } else { encore::DISABLED }),
                    enabled: self.enabled(it),
                };
                encore::row(
                    &cs,
                    g,
                    r(list.x, list.y + i as f32 * ROW_H, list.w, ROW_H),
                    &encore::BLADE,
                    &row,
                    on && i == focus_row,
                    op,
                );
            }
        }
    }
}
