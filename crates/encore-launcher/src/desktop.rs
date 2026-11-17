//! Linux: the AppImage's menu entry and icon in the player's own data folder, so GNOME and KDE show Encore's name and picture in the
//! application menu, the dock and the window list (as the FH2MP launcher's desktop.py). Wayland compositors match a window to its entry by
//! the window's app id ([`app_id`], the entry's file name); X11 desktops by the window's class, which is the program's file name (`encore`
//! in the AppImage, packaging/linux). Only for an Encore started from an AppImage outside /usr and /opt (a package ships its own entry),
//! and nothing here stops the dash from opening.

use std::path::{Path, PathBuf};

/// The window's app id and the entry's name: one per channel, so the dev launcher has an entry of its own.
pub fn app_id(dev: bool) -> &'static str {
    if dev { "encore-dev" } else { "encore" }
}

/// Writes or refreshes the entry and its icon for the AppImage this Encore runs from.
pub fn install_entry(dev: bool, icon_png: &[u8]) {
    let Some(image) = encore_core::selfupdate::running_appimage() else {
        return;
    };
    let real = std::fs::canonicalize(&image).unwrap_or_else(|_| image.clone());
    if real.starts_with("/usr/") || real.starts_with("/opt/") {
        return;
    }
    let Some(data) = data_home() else { return };
    match write_entry(&data, dev, &image, icon_png) {
        Ok(true) => tracing::info!(target: "desktop", entry = %data.join("applications").join(format!("{}.desktop", app_id(dev))).display(),
            exec = %image.display(), "desktop.entry_written"),
        Ok(false) => {}
        Err(e) => tracing::warn!(target: "desktop", error = %e, "desktop.entry_failed"),
    }
}

/// `$XDG_DATA_HOME`, else `~/.local/share`.
fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|d| Path::new(d).is_absolute())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// The entry and the icon under `data`. The icon's file name carries a hash of the picture (GNOME Shell caches an icon by its path and
/// never notices a changed file); the channel's older icons go. -> whether the entry changed.
fn write_entry(data: &Path, dev: bool, image: &Path, icon_png: &[u8]) -> std::io::Result<bool> {
    let id = app_id(dev);
    let icons = data.join("icons/hicolor/512x512/apps");
    std::fs::create_dir_all(&icons)?;
    let icon = icons.join(format!("{id}-{}.png", &encore_core::download::sha256_bytes(icon_png)[..8]));
    if !icon.is_file() {
        encore_core::paths::atomic_write(&icon, icon_png, 0o644, false)?;
    }
    for old in std::fs::read_dir(&icons)?.flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if old.path() != icon && is_channel_icon(&name, id) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let entry = data.join("applications").join(format!("{id}.desktop"));
    let text = entry_text(dev, image, &icon);
    if std::fs::read_to_string(&entry).is_ok_and(|t| t == text) {
        return Ok(false);
    }
    std::fs::create_dir_all(entry.parent().unwrap_or(data))?;
    encore_core::paths::atomic_write(&entry, text.as_bytes(), 0o755, false)?;
    Ok(true)
}

/// `<id>-<8 hex>.png`, and not the other channel's (`encore-dev-…` is not `encore`'s).
fn is_channel_icon(name: &str, id: &str) -> bool {
    name.strip_prefix(id)
        .and_then(|r| r.strip_prefix('-'))
        .and_then(|r| r.strip_suffix(".png"))
        .is_some_and(|h| h.len() == 8 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The entry (Desktop Entry Specification 1.5).
fn entry_text(dev: bool, image: &Path, icon: &Path) -> String {
    let id = app_id(dev);
    let (name, args) = if dev { ("Encore (dev)", " --dev") } else { ("Encore", "") };
    format!(
        "[Desktop Entry]\nType=Application\nName={name}\nComment=Forza online\nExec={}{args}\nIcon={}\nCategories=Game;\nTerminal=false\n\
         StartupNotify=true\nStartupWMClass={id}\n",
        exec_arg(&image.to_string_lossy()),
        icon.display()
    )
}

/// A path as one quoted argument of Exec: `"`, `` ` ``, `$` and `\` take a backslash inside the quotes, every backslash is then doubled
/// (the string escape, applied before the quoting), and `%` is `%%` (a field code otherwise).
fn exec_arg(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_starts_the_appimage_of_its_channel() {
        let t = entry_text(
            false,
            Path::new("/home/a/Games/Encore-2.0.0-x86_64.AppImage"),
            Path::new("/i/encore-0123abcd.png"),
        );
        assert!(t.contains("\nExec=\"/home/a/Games/Encore-2.0.0-x86_64.AppImage\"\n"), "{t}");
        assert!(t.contains("\nName=Encore\n") && t.contains("\nStartupWMClass=encore\n") && t.contains("\nIcon=/i/encore-0123abcd.png\n"));
        let t = entry_text(true, Path::new("/x/Encore.AppImage"), Path::new("/i/encore-dev-0123abcd.png"));
        assert!(
            t.contains("\nExec=\"/x/Encore.AppImage\" --dev\n") && t.contains("\nStartupWMClass=encore-dev\n"),
            "{t}"
        );
    }

    #[test]
    fn a_path_with_quotes_dollars_and_percent_stays_one_argument() {
        assert_eq!(
            exec_arg("/a b/100%/\"q\"/$HOME/`x`/c\\d"),
            r#""/a b/100%%/\\"q\\"/\\$HOME/\\`x\\`/c\\\\d""#
        );
    }

    #[test]
    fn only_the_channels_own_older_icons_go() {
        assert!(is_channel_icon("encore-0123abcd.png", "encore"));
        assert!(!is_channel_icon("encore-dev-0123abcd.png", "encore"));
        assert!(is_channel_icon("encore-dev-0123abcd.png", "encore-dev"));
        assert!(!is_channel_icon("encore-other.png", "encore"));
    }

    #[test]
    fn the_entry_and_icon_are_written_once_and_replace_older_icons() {
        let d = std::env::temp_dir().join(format!("encore-desktop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let icons = d.join("icons/hicolor/512x512/apps");
        std::fs::create_dir_all(&icons).unwrap();
        std::fs::write(icons.join("encore-ffffffff.png"), b"old").unwrap();
        std::fs::write(icons.join("encore-dev-ffffffff.png"), b"dev's").unwrap();
        let image = Path::new("/home/a/Encore.AppImage");
        assert!(write_entry(&d, false, image, b"png").unwrap());
        assert!(!write_entry(&d, false, image, b"png").unwrap(), "unchanged");
        let mut names: Vec<String> = std::fs::read_dir(&icons)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let own = format!("encore-{}.png", &encore_core::download::sha256_bytes(b"png")[..8]);
        assert_eq!(names, [own.as_str(), "encore-dev-ffffffff.png"]);
        let entry = std::fs::read_to_string(d.join("applications/encore.desktop")).unwrap();
        assert!(entry.contains(&format!("Icon={}", icons.join(&own).display())));
        std::fs::remove_dir_all(&d).ok();
    }
}
