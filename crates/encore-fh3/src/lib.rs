//! Forza Horizon 3 for Encore Launcher: everything that names FH3. The FH3MP service runs beside FH2MP's (the same accounts, its own
//! server at fh3-api.forza.scuffed.af); its files come from the signed releases of the public GitHub repository Charelene/FH3MP.

/// The game's name as the launcher shows it.
pub const NAME: &str = "Forza Horizon 3";
/// FH3's title in Azimuth's `data/azimuth.ini` (`[title-4ce1dfab]`).
pub const AZIMUTH_TITLE: &str = "4ce1dfab";
/// The package identity in the game folder's `Mount/AppxManifest.xml`, and the one build FH3MP is made for.
pub const PACKAGE: &str = "Opus";
pub const PACKAGE_VERSION: &str = "1.0.125.0";
/// Its save folder name (data/titles/<id>).
pub const TITLE_DIR: &str = "4CE1DFAB";

/// FH3 as Azimuth knows it.
pub const TITLE: encore_core::azimuth::Title = encore_core::azimuth::Title {
    id: AZIMUTH_TITLE,
    name: NAME,
    package: PACKAGE,
    exe: "forza_durango_release_final.exe",
};

/// Where the FH3MP files are released.
pub const RELEASES_REPO: &str = "Charelene/FH3MP";
/// The public half of the FH3MP release key (server/cmd/fh3mp-release keygen; the private half stays with the maintainer, never on
/// GitHub). `FH3MP_RELEASE_PUBKEY` replaces it for tests.
pub const RELEASE_PUBKEY_B64: &str = "aqlOiXlQwthqMQdpvEIgA+UYgf/QpoOo2a7z6AfTDHo=";

/// The FH3MP server of each channel; `ENCORE_FH3_API` (or the `games.fh3.server` setting) names another.
pub const SERVER_STABLE: &str = "https://fh3-api.forza.scuffed.af";
pub const SERVER_DEV: &str = "https://fh3-dev-api.forza.scuffed.af";

pub mod pack;
pub mod play;
pub mod shimini;

pub fn release_pubkey() -> String {
    std::env::var("FH3MP_RELEASE_PUBKEY").unwrap_or_else(|_| RELEASE_PUBKEY_B64.to_string())
}

/// The release feed Encore reads FH3's pack from (and Encore 2.0.x its own updates; a build with Encore's own release key reads
/// Charelene/Encore-Launcher's, encore-core selfupdate.rs feed). `ENCORE_RELEASES=<url>` reads a test feed instead: a server in GitHub's
/// layout (`<url>/repos/<repo>/releases`, `<url>/<repo>/releases/download/<tag>/<file>`) whose manifests are signed with
/// `FH3MP_RELEASE_PUBKEY`'s key.
pub fn releases() -> encore_core::manifest::Releases {
    let mut r = encore_core::manifest::Releases::github(RELEASES_REPO);
    r.pubkey = release_pubkey();
    if let Ok(base) = std::env::var("ENCORE_RELEASES")
        && !base.trim().is_empty()
    {
        let base = base.trim().trim_end_matches('/').to_string();
        tracing::warn!(target: "update", feed = %base, "update.test_feed");
        (r.base, r.api) = (base.clone(), base);
    }
    r
}

#[cfg(test)]
mod tests {
    /// Encore's updates come from these releases while it has no key of its own (encore-core selfupdate.rs CARRIER_*): the same
    /// repository and key as FH3's pack.
    #[test]
    fn encore_updates_from_the_releases_and_key_of_fh3mp() {
        assert_eq!(encore_core::selfupdate::CARRIER_REPO, super::RELEASES_REPO);
        assert_eq!(encore_core::selfupdate::CARRIER_PUBKEY_B64, super::RELEASE_PUBKEY_B64);
    }
}
