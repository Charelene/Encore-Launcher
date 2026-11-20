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
    // the FH2MP launcher's entry for this very file (its updater put Encore there): it becomes Encore's, and Encore's own stays out of
    // the menu, so the menu has one Encore and a dash favourite that names the old entry keeps working
    let renamed = rename_old_entry(data, dev, image, &icon)?;
    let entry = data.join("applications").join(format!("{id}.desktop"));
    let mut text = entry_text(dev, image, &icon);
    if renamed.is_some() {
        text.push_str("NoDisplay=true\n");
    }
    if std::fs::read_to_string(&entry).is_ok_and(|t| t == text) {
        return Ok(renamed == Some(true));
    }
    std::fs::create_dir_all(entry.parent().unwrap_or(data))?;
    encore_core::paths::atomic_write(&entry, text.as_bytes(), 0o755, false)?;
    Ok(true)
}

/// The FH2MP launcher's menu entry (launcher/fh2mp_launcher/desktop.py: `fh2mp-launcher.desktop`, `fh2mp-launcher-dev.desktop` for its
/// dev launcher), when its Exec starts `image`. Once its updater has copied Encore over that AppImage the entry starts Encore, under
/// FH2MP's name and picture: its Name, Comment, Icon and StartupWMClass become Encore's, its Exec and everything else stay. None: no such
/// entry for this file; Some(whether it changed).
fn rename_old_entry(data: &Path, dev: bool, image: &Path, icon: &Path) -> std::io::Result<Option<bool>> {
    let path = data
        .join("applications")
        .join(if dev { "fh2mp-launcher-dev.desktop" } else { "fh2mp-launcher.desktop" });
    let Ok(old) = std::fs::read_to_string(&path) else { return Ok(None) };
    let starts_image = old.lines().any(|l| {
        l.strip_prefix("Exec=")
            .map(|v| {
                let v = v.trim();
                v.strip_prefix('"')
                    .and_then(|q| q.split('"').next())
                    .unwrap_or_else(|| v.split(' ').next().unwrap_or(""))
            })
            .is_some_and(|exe| Path::new(exe) == image)
    });
    if !starts_image {
        return Ok(None);
    }
    let name = if dev { "Encore (dev)" } else { "Encore" };
    let new: String = old
        .lines()
        .map(|l| match l.split_once('=').map(|(k, _)| k) {
            Some("Name") => format!("Name={name}"),
            Some("Comment") => "Comment=Forza online".to_string(),
            Some("Icon") => format!("Icon={}", icon.display()),
            Some("StartupWMClass") => format!("StartupWMClass={}", app_id(dev)),
            _ => l.to_string(),
        })
        .map(|l| l + "\n")
        .collect();
    if new == old {
        return Ok(Some(false));
    }
    encore_core::paths::atomic_write(&path, new.as_bytes(), 0o755, false)?;
    tracing::info!(target: "desktop", entry = %path.display(), exec = %image.display(), why = "the FH2MP launcher's entry starts this AppImage, which is Encore now",
        "desktop.old_entry_renamed");
    Ok(Some(true))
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

    /// The FH2MP launcher's entry, as its desktop.py writes it, for the AppImage its updater copied Encore over.
    fn fh2mp_entry(exe: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=FH2MP\nComment=Forza Horizon 2 online\nExec=\"{exe}\"\nIcon=/d/icons/hicolor/256x256/apps/\
             fh2mp-launcher-0a1b2c3d.png\nCategories=Game;\nTerminal=false\nStartupWMClass=fh2mp-launcher\n"
        )
    }

    #[test]
    fn the_fh2mp_launchers_entry_for_this_appimage_becomes_encores_and_keeps_its_exec() {
        let d = std::env::temp_dir().join(format!("encore-desktop-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let apps = d.join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        let old = apps.join("fh2mp-launcher.desktop");
        let image = Path::new("/home/a/Applications/FH2MP-Launcher-1.4.8-x86_64.AppImage");
        std::fs::write(&old, fh2mp_entry(&image.to_string_lossy())).unwrap();
        assert!(write_entry(&d, false, image, b"png").unwrap());
        let icon = d
            .join("icons/hicolor/512x512/apps")
            .join(format!("encore-{}.png", &encore_core::download::sha256_bytes(b"png")[..8]));
        let renamed = std::fs::read_to_string(&old).unwrap();
        assert_eq!(
            renamed,
            format!(
                "[Desktop Entry]\nType=Application\nName=Encore\nComment=Forza online\nExec=\"{}\"\nIcon={}\nCategories=Game;\n\
                 Terminal=false\nStartupWMClass=encore\n",
                image.display(),
                icon.display()
            )
        );
        // Encore's own entry is there for the window's app id, out of the menu: one Encore in it
        let own = std::fs::read_to_string(apps.join("encore.desktop")).unwrap();
        assert!(own.ends_with("NoDisplay=true\n"), "{own}");
        assert!(!write_entry(&d, false, image, b"png").unwrap(), "unchanged the second time");

        // an entry for another file (a FH2MP launcher kept beside Encore) is the player's: untouched, and Encore's entry is in the menu
        let other = "/home/a/Apps/FH2MP-Launcher-1.4.8-x86_64.AppImage";
        std::fs::write(&old, fh2mp_entry(other)).unwrap();
        assert!(write_entry(&d, false, Path::new("/home/a/Encore.AppImage"), b"png").unwrap());
        assert_eq!(std::fs::read_to_string(&old).unwrap(), fh2mp_entry(other));
        assert!(!std::fs::read_to_string(apps.join("encore.desktop")).unwrap().contains("NoDisplay"));
        std::fs::remove_dir_all(&d).ok();
    }
}
