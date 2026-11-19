//! The supported combination of this release (launcher/fh2mp_launcher/constants.py, FH2MP main 7070ceb): the third-party mods the launcher
//! installs, each pinned by its release zip's SHA-256 and size and the DLL inside it. The FH2MP mirror keeps the exact pinned files (the
//! authors replace release assets in place); every download is checked against the pin wherever it came from.

pub const MIRROR_BASE: &str = encore_core::azimuth_install::MIRROR_BASE;

/// One pinned third-party release.
#[derive(Debug)]
pub struct Upstream {
    pub key: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    pub license: &'static str,
    pub version: &'static str,
    /// The author's release asset.
    pub url: &'static str,
    /// FH2MP's copy (tried first).
    pub mirror: &'static str,
    pub sha256: &'static str,
    pub size: u64,
    /// The DLL inside the zip that identifies the build.
    pub dll: &'static str,
    pub dll_sha256: &'static str,
    /// file in the zip -> where it goes in the Azimuth folder
    pub files: &'static [(&'static str, &'static str)],
    /// Azimuth-folder file -> SHA-256 it must have (beyond the DLL)
    pub file_sha256: &'static [(&'static str, &'static str)],
    /// The registry slug (fh2mods.com) of this mod: the mod manager keeps it at this pin.
    pub registry: &'static str,
}

impl Upstream {
    pub fn zip_name(&self) -> &'static str {
        self.url.rsplit('/').next().unwrap_or(self.url)
    }

    /// The author's own page of the mod: the GitHub repository its release is in.
    pub fn page(&self) -> String {
        self.url.split("/releases/").next().unwrap_or(self.url).to_string()
    }
}

macro_rules! same {
    ($($p:literal),* $(,)?) => { &[$(($p, $p)),*] };
}

pub const PLATFORM: Upstream = Upstream {
    key: "platform",
    name: "FH2 Mod Platform",
    author: "Trinculo54",
    license: "MIT",
    version: "2.9.0",
    url: "https://github.com/Trinculo54/fh2-mod-platform/releases/download/v2.9.0/FH2-Mod-Platform-v2.9.0.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/FH2-Mod-Platform-v2.9.0.zip",
    sha256: "1078c9629bb866af70092c934e6af12df31ca2dd6ecb99953ac6ee9e0bee819e",
    size: 4103212,
    dll: "d3dcompiler_47.dll",
    dll_sha256: "fdb970d9f98329526eb7427ded89fb1504615db7cfd30735b833d9fdd1173f35",
    files: &[
        ("d3dcompiler_47.dll", "d3dcompiler_47.dll"),
        ("DWrite.dll", "DWrite.dll"),
        ("LICENSE.txt", "LICENSE-FH2ModPlatform.txt"),
        ("LICENSE-MinHook.txt", "LICENSE-MinHook.txt"),
    ],
    file_sha256: &[],
    registry: "fh2-mod-platform",
};

/// The Weather Control page of one language.
macro_rules! concat_wc {
    ($lang:literal) => {
        concat!(
            "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_",
            $lang,
            ".xaml"
        )
    };
}

pub const EXTRA_OPTIONS: Upstream = Upstream {
    key: "extraOptions",
    name: "FH2 Extra Options",
    author: "RokkuDayo",
    license: "GPL-3.0",
    version: "0.6.1",
    url: "https://github.com/RokkuDayo/ForzaHorizon2_ExtraOptions/releases/download/Azimuth_v1.0.4/Forza_XB1_Extra_Options_0.6.1-Azimuth.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/Forza_XB1_Extra_Options_0.6.1-Azimuth.zip",
    sha256: "63f524843a0b332752eccfe737ce3892f4c84f1d69288552855003d23524efd9",
    size: 1305861,
    dll: "winmm.dll",
    dll_sha256: "97c3eec397b355431c61f7e9cdbe603d13db4290bb69c86c55e3806519811508",
    files: same!(
        "winmm.dll",
        "FH2_ExtraOptions.ini",
        "mods/Forza Horizon 2/Extra Options - Garage Revving/mod.json",
        "mods/Forza Horizon 2/Extra Options - Garage Revving/plugins/EO_GarageEngineRev.dll",
        "mods/Forza Horizon 2/Extra Options - Garage Revving/plugins/EO_GarageEngineRev.ini",
        "mods/Forza Horizon 2/Extra Options - Model Fixes/mod.json",
        "mods/Forza Horizon 2/Extra Options - Model Fixes/media/cars/DOD_ViperGTSACR_99/DOD_ViperGTSACR_99.carbin.json",
        "mods/Forza Horizon 2/Extra Options - Model Fixes/media/cars/DOD_ViperGTSACR_99/scene/Exterior/Doors/wingMirrorL_a.modelbin",
        "mods/Forza Horizon 2/Extra Options - Weather Control/mod.json",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_BR.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_CHT.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_CZ.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_DE.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_EN.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_ES.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_FR.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_GB.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_HU.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_IT.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_JP.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_KO.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_MX.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_NL.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_PL.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl/Media/UI/Scenes/Anthem/EO_WeatherControl_RU.xaml",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl.dll",
        "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl.ini",
    ),
    file_sha256: &[
        (
            "mods/Forza Horizon 2/Extra Options - Garage Revving/mod.json",
            "4f70c5538490f61011f854c7afcdcea91658417aa54bafad98c5e61ea28af00f",
        ),
        (
            "mods/Forza Horizon 2/Extra Options - Garage Revving/plugins/EO_GarageEngineRev.dll",
            "ba6b6df6446c1c0d9f6045759b57e215ba00fe26b9d40e075907dffd56e98031",
        ),
        (
            "mods/Forza Horizon 2/Extra Options - Model Fixes/mod.json",
            "275486dd81edf2e82852cf9b21a9088e356862a08ad4ae46af71ec4b1fc90dfe",
        ),
        (
            "mods/Forza Horizon 2/Extra Options - Model Fixes/media/cars/DOD_ViperGTSACR_99/DOD_ViperGTSACR_99.carbin.json",
            "0d51924f4c48c73672d4891e4b4c1d863bfcd427cb1bbc65fccc469a0f7373be",
        ),
        (
            "mods/Forza Horizon 2/Extra Options - Model Fixes/media/cars/DOD_ViperGTSACR_99/scene/Exterior/Doors/wingMirrorL_a.modelbin",
            "8e1b7c6e125e348975841990af0d2436c3c957cd1ca56661f071041d3e82e668",
        ),
        (
            "mods/Forza Horizon 2/Extra Options - Weather Control/mod.json",
            "c9db7aba66c70b42d80d7199f83e989ea8c4a3141ebb7a8a30f0e48d311a1851",
        ),
        (concat_wc!("BR"), "b123f1706f8838c2d49b27bb8c995c2ec18c2cb1d04a44bff1f44e6a3d8cc4bc"),
        (concat_wc!("CHT"), "b4b9d1dbe708c01f408aac94ee3ae74145a6cef219e76900a05b552e4a4c5c0b"),
        (concat_wc!("CZ"), "f360b02218c19748b18e7e06c232d6cd026d3213a099f5cd6d0dec8cce0b249f"),
        (concat_wc!("DE"), "512198de83cd0440d5b68a8fc8dc3b74ed3674f5c949d73a55a170e9e3b5923a"),
        (concat_wc!("EN"), "314aa157f18f42f9ec36ae4c38cd2a78da627608770363db275afd86a7a36102"),
        (concat_wc!("ES"), "000a5e4ff23899eee5e2d77e8d378ddbfad4f0e6349ed8c550c8369f3fc18115"),
        (concat_wc!("FR"), "4b182ff6f60cfc672bb406c48813bd37978c3b56cd20c87816b81f12c386d5e1"),
        (concat_wc!("GB"), "314aa157f18f42f9ec36ae4c38cd2a78da627608770363db275afd86a7a36102"),
        (concat_wc!("HU"), "608c91827e84445ba0ae1f56884a9abfd302a77debe87821b1cf3605c743665b"),
        (concat_wc!("IT"), "b881efda0d35b8eb49dafcf6fdb25e1f75a40e36d8e0163b6e74f2ca77398abe"),
        (concat_wc!("JP"), "596cc2b192369c076bea72eccf9ab318fbffc3fd71b679d6eff643804ea44bf1"),
        (concat_wc!("KO"), "59fef45cea1fc0276c05bbbfc2e03478cce51f73c2e92b65c17746b713223bf0"),
        (concat_wc!("MX"), "000a5e4ff23899eee5e2d77e8d378ddbfad4f0e6349ed8c550c8369f3fc18115"),
        (concat_wc!("NL"), "6acbb97480ff59800f9017d83ac72ef96034376880faf63ab5e5d7efde233499"),
        (concat_wc!("PL"), "5f9b9b0f76ba658547c55c15f7a320ce325655d8f3426bd51ec019b416138557"),
        (concat_wc!("RU"), "7481aca0221de0f62b15030ebc0073d7cb0d6d36f673883b59203b76bf182923"),
        (
            "mods/Forza Horizon 2/Extra Options - Weather Control/plugins/EO_WeatherControl.dll",
            "5399ac6225c5a038af6bef96fa9f3224505c68f6acf91fbef4edba19d349b4c9",
        ),
    ],
    registry: "extra-options",
};

pub const HONK_HONK: Upstream = Upstream {
    key: "honkHonk",
    name: "HonkHonk",
    author: "suderek22",
    license: "GPL-3.0",
    version: "0.4.0",
    url: "https://github.com/suderek22/FH2_HonkHonk/releases/download/v0.4.0-online/HonkHonk_v0.4.0.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/HonkHonk_v0.4.0.zip",
    sha256: "bb2897d600b1e9f1c27a0d5e6ea51cbd39cf5cefb18bd55aa5f72b368e535338",
    size: 5716949,
    dll: "HonkHonk_v0.4.0/fh2-mods/HonkHonk.dll",
    dll_sha256: "b42484b7f70f46d5e92b3c53194c856d1d09aefb81223d55eee1701b0f182bf4",
    files: &[
        ("HonkHonk_v0.4.0/fh2-mods/HonkHonk.dll", "fh2-mods/HonkHonk.dll"),
        ("HonkHonk_v0.4.0/fh2-mods/HonkHonk.ini", "fh2-mods/HonkHonk.ini"),
        (
            "HonkHonk_v0.4.0/fh2-mods/HonkHonk/HZ2_SFX_HonkHonk.bank",
            "fh2-mods/HonkHonk/HZ2_SFX_HonkHonk.bank",
        ),
    ],
    file_sha256: &[
        (
            "fh2-mods/HonkHonk.dll",
            "b42484b7f70f46d5e92b3c53194c856d1d09aefb81223d55eee1701b0f182bf4",
        ),
        (
            "fh2-mods/HonkHonk/HZ2_SFX_HonkHonk.bank",
            "6f657bf3258670838bdaef1d1b18dfa198d11e39efa961d1fb2f036fce501063",
        ),
    ],
    registry: "honkhonk",
};

pub const ANNA: Upstream = Upstream {
    key: "anna",
    name: "FH2 ANNA",
    author: "qiangqiang101",
    license: "MIT",
    version: "1.2.4",
    url: "https://github.com/qiangqiang101/FH2-ANNA/releases/download/1.2.4/FH2ANNA-1.2.4.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/FH2ANNA-1.2.4.zip",
    sha256: "959b5caad7185a93a5216a7bdd1aa08e95d925d7c47060d44932f18b60d4a9ad",
    size: 2209500,
    dll: "fh2-mods/FH2ANNA.dll",
    dll_sha256: "7b4d1f2eb38e7bd8aa13df355cdfba0338371e3faf281ae122dc7bc865630a5d",
    files: same!("fh2-mods/FH2ANNA.dll"),
    file_sha256: &[("fh2-mods/FH2ANNA.dll", "7b4d1f2eb38e7bd8aa13df355cdfba0338371e3faf281ae122dc7bc865630a5d")],
    registry: "fh2-anna",
};

pub const ACHIEVEMENTS: Upstream = Upstream {
    key: "achievements",
    name: "Achievements",
    author: "Trinculo54",
    license: "GPL-3.0",
    version: "1.0.2",
    url: "https://github.com/Trinculo54/fh2-achievements/releases/download/v1.0.2/Achievements-v1.0.2.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/Achievements-v1.0.2.zip",
    sha256: "7655cdb7a4ceb65d4703f83fbf2afaa0e199545d089e8f1a56abd2ed0a1bc188",
    size: 2780646,
    dll: "fh2-mods/Achievements.dll",
    dll_sha256: "4b487ee0fc825bfd22ad13e638b051a1b16fa822815f92554dd8274e6bedb316",
    files: same!("fh2-mods/Achievements.dll"),
    file_sha256: &[(
        "fh2-mods/Achievements.dll",
        "4b487ee0fc825bfd22ad13e638b051a1b16fa822815f92554dd8274e6bedb316",
    )],
    registry: "achievements",
};

pub const NITRO_SYSTEM: Upstream = Upstream {
    key: "nitroSystem",
    name: "NitroSystem",
    author: "qiangqiang101",
    license: "MIT",
    version: "2.0.0",
    url: "https://github.com/qiangqiang101/FH2-NitroSystem/releases/download/2.0.0/FnFNitro-2.0.0.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/FnFNitro-2.0.0.zip",
    sha256: "24ad49c4472387b61ec9ad638f8e4f0b5cfd7ceedf2fecb0948aa9e7fb5ea7af",
    size: 2573107,
    dll: "FnFNitro-2.0.0/azimuth-windows/fh2-mods/FnFNitro.dll",
    dll_sha256: "a695c4a858e949001fab185db56e5f0365d14061dd3bcb6dfe0a5b3179c37325",
    files: &[("FnFNitro-2.0.0/azimuth-windows/fh2-mods/FnFNitro.dll", "fh2-mods/FnFNitro.dll")],
    file_sha256: &[(
        "fh2-mods/FnFNitro.dll",
        "a695c4a858e949001fab185db56e5f0365d14061dd3bcb6dfe0a5b3179c37325",
    )],
    registry: "fh2-nitrosystem",
};

pub const UNDERGLOW: Upstream = Upstream {
    key: "underglow",
    name: "Underglow",
    author: "qiangqiang101",
    license: "MIT",
    version: "1.1.0",
    url: "https://github.com/qiangqiang101/FH2-Underglow/releases/download/1.1.0/Underglow-1.1.0.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/Underglow-1.1.0.zip",
    sha256: "085063290b3973efe7474ef4973b75f7d48f224bc6b97dd8c541fff413814a3d",
    size: 1884126,
    dll: "fh2-mods/Underglow.dll",
    dll_sha256: "6c37dd4384b6e94007574c0f69631957a7a30a3da489d570c068ee13ee880faa",
    files: same!("fh2-mods/Underglow.dll"),
    file_sha256: &[(
        "fh2-mods/Underglow.dll",
        "6c37dd4384b6e94007574c0f69631957a7a30a3da489d570c068ee13ee880faa",
    )],
    registry: "fh2underglow",
};

pub const ALL: [&Upstream; 7] = [&PLATFORM, &EXTRA_OPTIONS, &HONK_HONK, &ANNA, &ACHIEVEMENTS, &NITRO_SYSTEM, &UNDERGLOW];

/// The Extra Options build launchers up to 1.3.2 installed (0.4.4): only to recognise FH2MP's own earlier install.
pub const RETIRED_EO_VERSION: &str = "0.4.4";
pub const RETIRED_EO_DLL: &str = "c69697d015416973fdd763005bbe23d5b68f9c8acfef1165db0bbf02b8493213";
pub const RETIRED_EO_PACKAGES: &[(&str, &[(&str, &str)])] = &[
    (
        "Extra Options - Garage Revving",
        &[
            ("mod.json", "4f70c5538490f61011f854c7afcdcea91658417aa54bafad98c5e61ea28af00f"),
            (
                "plugins/EO_GarageEngineRev.dll",
                "eb48f446f22eca24d6cc93f25d6a70bd60c387a8d3ef675921cc3ab1d1bc5e17",
            ),
        ],
    ),
    (
        "Extra Options - Weather Control",
        &[
            ("mod.json", "d5e10b1ae3c33e414d2a21a41887bf3c6bd5436192afa726d118297ff3bce547"),
            (
                "plugins/EO_WeatherControl.dll",
                "4df33e3bc229e43c00bb631f4c8543e6803a9cc677721df2883342831d67dc24",
            ),
        ],
    ),
];
/// The build launchers 1.3.3 to 1.4.0 installed (0.6.0).
pub const PREVIOUS_EO_VERSION: &str = "0.6.0";
pub const PREVIOUS_EO_DLL: &str = "2b88d0e0ce6888e43c8f772b60e30968576f2304ee227b3378ebf26e535eb70c";

/// The Guide's achievement toast: the Xbox app's and Game Bar's sounds and pictures, on the FH2MP mirror, by name -> (SHA-256, size).
/// `v2/` (2026-11-18): the same set with the user's new regular sound (ach-sound-normal.wav, NotifyPopup in stereo), which the Guide plays
/// in its FH2MP and Xbox One styles and the dash in the Encore theme; the first set stays where it was for the launchers that pin it.
pub const ACH_TOAST_BASE: &str = "https://forza.scuffed.af/media/forza-mirror/achievement-toast/v2/";
pub const ACH_TOAST_DIR: &str = "data/bin/achievement-toast";
pub const ACH_TOAST: &[(&str, &str, u64)] = &[
    ("Aurora.png", "7ac037f055f7c6affe74cf7bb8032250aff7ccaad5a4e41a71c236b4b8a699bc", 409851),
    (
        "DiamondIdleV2.png",
        "97a7e0c150aac11d2e3af05e818b805340e015233b4196bb7798b7cad7771b6e",
        69407,
    ),
    (
        "DiamondIntroV2.png",
        "0a1c322012bda71ffad03f83ab34b4043eb0f080fc932b0bc0d7a01e4c4ab70e",
        120134,
    ),
    (
        "DiamondOutroV2.png",
        "7bdb515a3eb6558222a9e7c6ee5dc0bd4e86afe397879a7e59d480e3fd39bc00",
        88112,
    ),
    (
        "MythicGlowA.png",
        "0bec700bef99ee0cfa3dc30544452ea00f94e2ba9d73ecb8d3684f2c9a922407",
        14159,
    ),
    (
        "MythicGlowB.png",
        "85ee8e421d8ddf1df30a06e6506f768e77d29726d40d1d14ee1eba231635d875",
        14309,
    ),
    (
        "MythicPulse.png",
        "cb5c91ce069248370b756ad4324758ea7b05c092995235e496caea9636f14249",
        5855,
    ),
    (
        "MythicV2Idle.png",
        "38b23dd5af3c3f50c75d16005f02a1b733f8e498f714b58c0615938185175fee",
        579146,
    ),
    (
        "MythicV2IdleHighlights.png",
        "232fa37d0d54108c253644cac4384f637f96bd5e483122ae04cb0cfcad723906",
        331917,
    ),
    (
        "MythicV2Intro.png",
        "074b97841f349419df49ef159decb0a8e1a0c739e29a86f3f4b39de6da6ed0e5",
        1196225,
    ),
    (
        "MythicV2IntroHighlights.png",
        "fb0133ad8bca1ac88a478a7ff0644b9818067e337add2355cc6068ac5f9d1df9",
        714283,
    ),
    (
        "MythicV2Outro.png",
        "434cb9724a026cf4e413f566391b9ca9c44219b06c77d7c54fc6dc2e57f0c587",
        358654,
    ),
    (
        "MythicV2OutroHighlights.png",
        "5b97b8082782b800dab1bf1436cb8e30cce1ce97c9cea06c8f4b10bfd1a0cc79",
        206534,
    ),
    ("Ripple.png", "25770cb8fa9e46d7d503013feaf05e8f4b5639396df4a9cdf0da0f94b928df66", 19755),
    (
        "ShimmerSparkle.png",
        "022643e679f3b8be28802ff529fc888ff29e74dfd0461e32d9f3ad46aba700ab",
        2100,
    ),
    ("TrophyIdle.png", "c2b66fbfb18e5191862046de7f36c3aba0fed714909bdc154619f8f637abb54a", 1315),
    (
        "TrophyIntro.png",
        "6097723f8f05fb687e931438cf44319941cd97a060803a4551d5935ec67bc67a",
        35745,
    ),
    (
        "TrophyOutro.png",
        "d16f0ae4012514184e4f4db2d3bd944a5e608924b2f497da7a048f3f64fb71b5",
        27084,
    ),
    ("gleam.png", "d89a2daacde9f789f9f939bb4af01446ec6e20c0d917c23ee055d037e7aba12f", 3811),
    (
        "ach-sound-mythic.wav",
        "a38be51bfd0ded8b5c6fc45ee852fca796f9735e4ac8b559df2e586edfb4e395",
        2647360,
    ),
    (
        "ach-sound-normal.wav",
        "0b5a724a2321e76b955cb693e6deb1ca3e0edb2fe52cd02cf7ef07bdffacea0e",
        297400,
    ),
    (
        "ach-sound-rare.wav",
        "a751d4c56801951fb47b98a4d0c6ccc2b9ec9b8adbe1bbe54acd4a56c259ee7e",
        2294656,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pin_is_complete() {
        for p in ALL {
            assert!(p.mirror.starts_with(MIRROR_BASE) && p.url.starts_with("https://github.com/"), "{}", p.key);
            assert_eq!(
                p.mirror.rsplit('/').next(),
                Some(p.zip_name()),
                "{}: mirror and release name differ",
                p.key
            );
            for h in std::iter::once(p.sha256)
                .chain(std::iter::once(p.dll_sha256))
                .chain(p.file_sha256.iter().map(|(_, h)| *h))
            {
                assert!(h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()), "{}", p.key);
            }
            assert!(
                p.files.iter().any(|(src, _)| *src == p.dll) || p.key == "platform",
                "{}: the DLL is not installed",
                p.key
            );
            for (dest, _) in p.file_sha256 {
                assert!(p.files.iter().any(|(_, d)| d == dest), "{}: {dest} pinned but not installed", p.key);
            }
        }
        assert_eq!(EXTRA_OPTIONS.files.iter().filter(|(_, d)| d.ends_with(".xaml")).count(), 16);
    }

    #[test]
    fn a_pins_page_is_its_authors_repository() {
        assert_eq!(HONK_HONK.page(), "https://github.com/suderek22/FH2_HonkHonk");
        assert_eq!(PLATFORM.page(), "https://github.com/Trinculo54/fh2-mod-platform");
        for p in ALL {
            assert_eq!(p.page().matches('/').count(), 4, "{}", p.key);
        }
    }
}
