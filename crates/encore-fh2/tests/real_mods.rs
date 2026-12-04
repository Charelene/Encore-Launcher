//! The real pinned files end to end: Azimuth 1.0.4 from its ZIP, then every pinned mod from the zips `encore-launcher --cli pins` put in a
//! cache, installed into a fresh folder, each read back as complete. Needs ENCORE_AZIMUTH_ZIP and ENCORE_PIN_CACHE (release/ci.sh sets them
//! from ENCORE_TEST_DATA and ENCORE_REQUIRE_DATA, so a missing file fails the test; see encore_core::prereq).

use std::path::Path;

use encore_core::prereq;
use encore_fh2::{addons, extra, pins, shim, upstream};

#[test]
fn every_pinned_mod_installs_and_reads_back_complete() {
    let name = "real_mods::every_pinned_mod_installs_and_reads_back_complete";
    let zip = prereq::data(name, "ENCORE_AZIMUTH_ZIP", "the pinned azimuth-windows-1.0.4.zip");
    let cache = prereq::data(name, "ENCORE_PIN_CACHE", "a folder with the seven pinned mod zips");
    let (Some(zip), Some(cache)) = (zip, cache) else {
        return;
    };
    let az = std::env::temp_dir().join(format!("encore-real-mods-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&az);
    encore_core::azimuth_install::install(Path::new(&zip), &az, &|| false).unwrap();
    let files = |p: &pins::Upstream| upstream::read_zip(p, &cache.join(p.zip_name())).unwrap();

    assert!(!shim::platform_ok(&az));
    shim::install_platform(&az, &files(&pins::PLATFORM)).unwrap();
    assert!(shim::platform_ok(&az));
    assert_eq!(shim::platform_installed(&az).as_deref(), Some(pins::PLATFORM.version));

    let did = extra::install(&az, &files(&pins::EXTRA_OPTIONS)).unwrap();
    assert!(did.last().unwrap().starts_with("installed FH2 Extra Options 0.6.1"), "{did:?}");
    assert!(extra::complete(&az));
    assert_eq!(extra::installed(&az), (true, "0.6.1".to_string(), "1.0.4".to_string()));
    // the settings file came with the toggles already off the right stick
    let ini = std::fs::read(az.join(extra::EXTRA_INI)).unwrap();
    assert_eq!(extra::swap_stick_bindings_bytes(&ini).1, 0);
    assert!(
        extra::install(&az, &files(&pins::EXTRA_OPTIONS))
            .unwrap()
            .iter()
            .all(|d| !d.starts_with("installed mods"))
    );

    addons::install_honk(&az, &files(&pins::HONK_HONK)).unwrap();
    assert!(addons::honk_complete(&az));
    addons::install_anna(&az, &files(&pins::ANNA)).unwrap();
    assert!(addons::anna_complete(&az));
    addons::install_achievements(&az, &files(&pins::ACHIEVEMENTS)).unwrap();
    assert_eq!(addons::achievements_installed(&az), (true, "1.0.2".to_string()));
    addons::install_nitro(&az, &files(&pins::NITRO_SYSTEM)).unwrap();
    assert_eq!(addons::nitro_installed(&az).0, addons::Nitro::Switch, "2.0.0 has the off switch");
    addons::install_underglow(&az, &files(&pins::UNDERGLOW)).unwrap();
    assert!(addons::underglow_installed(&az).0);
    assert_eq!(addons::nitro_online(&az, "").unwrap().0, "1");
    std::fs::remove_dir_all(&az).ok();
}

/// QuickChat's release zip as pinned: the download checks out and only its DLL comes out of it (its own platform DLLs stay in the zip).
/// Needs ENCORE_PIN_CACHE with QuickChat-v0.4.1.zip in it.
#[test]
fn quick_chat_release_gives_its_dll_only() {
    let name = "real_mods::quick_chat_release_gives_its_dll_only";
    let Some(cache) = prereq::data(name, "ENCORE_PIN_CACHE", "a folder with the pinned QuickChat-v0.4.1.zip") else {
        return;
    };
    let zip = cache.join(pins::QUICK_CHAT.zip_name());
    let files = upstream::read_zip(&pins::QUICK_CHAT, &zip).unwrap();
    assert_eq!(files.keys().collect::<Vec<_>>(), vec!["fh2-mods/QuickChat.dll"]);
    let az = std::env::temp_dir().join(format!("encore-quickchat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&az);
    std::fs::create_dir_all(&az).unwrap();
    addons::install_quick_chat(&az, &files).unwrap();
    assert!(addons::quick_chat_installed(&az).0);
    std::fs::remove_dir_all(&az).ok();
}
