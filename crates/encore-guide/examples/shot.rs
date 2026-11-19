//! A picture of the dash's Guide on its own, through eframe and wgpu as the dash draws it:
//!   cargo run -p encore-guide --example shot -- <out.png> [home|friends|messages|card] [width height]
//! The Guide opens on that page over a flat backdrop, without a session (no friends), and the window is saved after a second.

#[cfg(windows)]
fn main() {
    use encore_guide::{Config, Guide};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = std::path::PathBuf::from(args.first().cloned().unwrap_or_else(|| "guide-shot.png".into()));
    let page = args.get(1).cloned().unwrap_or_else(|| "friends".into());
    let w: f32 = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(1280.0);
    let h: f32 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(720.0);
    let dir = std::env::temp_dir().join("encore-guide-shot");
    let mut guide = Guide::start(Config {
        dir,
        gamertag: "Tester".into(),
        log: |l| eprintln!("{l}"),
    })
    .expect("one Guide");
    match page.as_str() {
        "home" => guide.toggle(),
        "messages" => guide.open_messages(),
        "card" => guide.open_profile(0x0009_0000_0000_0d01),
        _ => guide.open_friends(),
    }
    struct Shot {
        guide: Guide,
        out: std::path::PathBuf,
        frames: u32,
        shot: bool,
    }
    impl eframe::App for Shot {
        fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
            [0.16, 0.24, 0.35, 1.0]
        }
        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            let ctx = ui.ctx().clone();
            let rect = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::background());
            self.guide.paint(&ctx, &painter, rect);
            self.frames += 1;
            if self.frames >= 60 && !self.shot {
                self.shot = true;
                let (out, c) = (self.out.clone(), ctx.clone());
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.size;
                    let px: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
                    match image::RgbaImage::from_raw(w as u32, h as u32, px).map(|i| i.save(&out)) {
                        Some(Ok(())) => eprintln!("saved {}", out.display()),
                        _ => eprintln!("could not save {}", out.display()),
                    }
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                    c.request_repaint();
                });
            } else if !self.shot {
                ctx.request_repaint();
            }
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([w, h]),
        ..Default::default()
    };
    eframe::run_native(
        "encore-guide shot",
        options,
        Box::new(move |_| {
            Ok(Box::new(Shot {
                guide,
                out,
                frames: 0,
                shot: false,
            }))
        }),
    )
    .expect("eframe");
}

#[cfg(not(windows))]
fn main() {}
