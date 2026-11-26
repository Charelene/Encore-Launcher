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
    version: "2.9.1",
    url: "https://github.com/Trinculo54/fh2-mod-platform/releases/download/v2.9.1/FH2-Mod-Platform-v2.9.1.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/FH2-Mod-Platform-v2.9.1.zip",
    sha256: "cb939c014145af21e2338451378dbd49a8a46b43aa1abff7a2c2fa4cd8045889",
    size: 4172500,
    dll: "d3dcompiler_47.dll",
    dll_sha256: "81eff0ec5219659b16599618002ad3e166d47072d5b59b5fb861dd33e71c9b83",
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
    version: "1.0.0",
    url: "https://github.com/suderek22/FH2_HonkHonk/releases/download/v1.0.0/HonkHonk_v1.0.0.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/HonkHonk_v1.0.0.zip",
    sha256: "b2148386561b72b17d8ba98d973b0c05ba8e4535a4bb19c656d76403000b8e01",
    size: 10916411,
    dll: "fh2-mods/HonkHonk.dll",
    dll_sha256: "143371b4715b053e730f9ffb6c0ebaa449eccf1a888c1de10d1b50cb249b13a1",
    files: same!(
        "fh2-mods/HonkHonk.dll",
        "fh2-mods/HonkHonk.ini",
        "fh2-mods/HonkHonk/HZ2_SFX_HonkHonk.bank",
    ),
    file_sha256: &[
        (
            "fh2-mods/HonkHonk.dll",
            "143371b4715b053e730f9ffb6c0ebaa449eccf1a888c1de10d1b50cb249b13a1",
        ),
        (
            "fh2-mods/HonkHonk/HZ2_SFX_HonkHonk.bank",
            "26779fe53de9366d9ebed505ce271f1edb6624ec48f7663e75b0e55a824dc064",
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
    version: "2.0.1",
    url: "https://github.com/qiangqiang101/FH2-NitroSystem/releases/download/2.0.1/FnFNitro-2.0.1.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/FnFNitro-2.0.1.zip",
    sha256: "37f79a2bf50ca4a76b20496a1ef208ebebd226f1ffee9353f3f090e38e2dcd4b",
    size: 3445475,
    dll: "FnFNitro-2.0.1/azimuth-windows/fh2-mods/FnFNitro.dll",
    dll_sha256: "89fd76102054e433a727803a152242cbb3fff9dd0db265a2d2bede7b28f6f93b",
    files: &[("FnFNitro-2.0.1/azimuth-windows/fh2-mods/FnFNitro.dll", "fh2-mods/FnFNitro.dll")],
    file_sha256: &[(
        "fh2-mods/FnFNitro.dll",
        "89fd76102054e433a727803a152242cbb3fff9dd0db265a2d2bede7b28f6f93b",
    )],
    registry: "fh2-nitrosystem",
};

pub const UNDERGLOW: Upstream = Upstream {
    key: "underglow",
    name: "Underglow",
    author: "qiangqiang101",
    license: "MIT",
    version: "1.1.1",
    url: "https://github.com/qiangqiang101/FH2-Underglow/releases/download/1.1.1/Underglow-1.1.1.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/Underglow-1.1.1.zip",
    sha256: "c1757da52361d30dc7d159c366ec1aed9859e5813e9e5144c8566a817d9858c4",
    size: 2773865,
    dll: "fh2-mods/Underglow.dll",
    dll_sha256: "8aa8ec70d862c3e8a63a75f89ba9d1e0974edd9558fc4798843452d1ae683176",
    files: same!("fh2-mods/Underglow.dll"),
    file_sha256: &[(
        "fh2-mods/Underglow.dll",
        "8aa8ec70d862c3e8a63a75f89ba9d1e0974edd9558fc4798843452d1ae683176",
    )],
    registry: "fh2underglow",
};

pub const ALL: [&Upstream; 7] = [&PLATFORM, &EXTRA_OPTIONS, &HONK_HONK, &ANNA, &ACHIEVEMENTS, &NITRO_SYSTEM, &UNDERGLOW];

/// PoliceLightbars (optional, off until ticked in Settings): amber and blue roof lightbars on 31 cars. Not in ALL: its release is 639 MiB and
/// is never read into memory (crate::lightbars installs it from the zip on disk), and it is not in the mod registry. The server's copy of its
/// car database with the add-on's rows (/v1/gamedb/lightbars) is made from this version's DLL.
pub const POLICE_LIGHTBARS: Upstream = Upstream {
    key: "lightbars",
    name: "PoliceLightbars",
    author: "suderek22",
    license: "MIT",
    version: "0.2.2",
    url: "https://github.com/suderek22/FH2_Lightbars/releases/download/v0.2.2/PoliceLightbars-v0.2.2.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/PoliceLightbars-v0.2.2.zip",
    sha256: "52f7a7a05cc4be4e1de264c7686e85640d99dab052f9ec0b84f1dc9da6c8172e",
    size: 669884803,
    dll: "fh2-mods/PoliceLightbars.dll",
    dll_sha256: "8c36810954b9666793fcee26a3069b50b92db6e7d29316a46a71899b372fe055",
    files: same!("fh2-mods/PoliceLightbars.dll"),
    file_sha256: &[(
        "fh2-mods/PoliceLightbars.dll",
        "8c36810954b9666793fcee26a3069b50b92db6e7d29316a46a71899b372fe055",
    )],
    registry: "",
};

/// QuickChat (optional, off until ticked in Settings): 16 fixed phrases in FH2 ANNA's menu, carried to the other players by FH2MP's quick chat
/// (FH2MP 1.5.2, PR #538). Only fh2-mods/QuickChat.dll is taken from the zip: its DWrite.dll / d3dcompiler_47.dll are its own platform build,
/// and the pinned FH2 Mod Platform stays. It loads online by default (no platform-online.txt line). Not in ALL: it is not in the mod registry.
pub const QUICK_CHAT: Upstream = Upstream {
    key: "quick-chat",
    name: "QuickChat",
    author: "Trinculo54",
    license: "GPL-3.0",
    version: "0.4.1",
    url: "https://github.com/Trinculo54/QuickChat/releases/download/v0.4.1/QuickChat-v0.4.1.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/QuickChat-v0.4.1.zip",
    sha256: "4c431740d4ea2614ac4296d960b62ce3c35e22372fb7bfe1a1c976831938c59b",
    size: 3982263,
    dll: "fh2-mods/QuickChat.dll",
    dll_sha256: "571bd9470a8e7d337ad37bc6ae16254b25fd193cb38b63ccaf57cf07c5f13123",
    files: same!("fh2-mods/QuickChat.dll"),
    file_sha256: &[(
        "fh2-mods/QuickChat.dll",
        "571bd9470a8e7d337ad37bc6ae16254b25fd193cb38b63ccaf57cf07c5f13123",
    )],
    registry: "",
};

/// LicencePlates (required): HORIZON plates with each player's own text, made by Philipp55112 (no licence file; its README asks not to reupload
/// it without credit). Not in ALL: its release is 116 MiB and is never read into memory (crate::plates installs it from the zip on disk), and it
/// is not in the mod registry. FH2MP's shim calls the generator inside this build's plugin to draw other players' plates, so the plugin's
/// hash is the one the shim checks too (shim/src/plates.inc).
pub const LICENCE_PLATES: Upstream = Upstream {
    key: "licencePlates",
    name: "LicencePlates",
    author: "Philipp55112",
    license: "no licence file",
    version: "1.0.0",
    url: "https://github.com/Philipp55112/fh2-licence-plate/releases/download/v1.0.0/LicencePlates_1.0.0.zip",
    mirror: "https://forza.scuffed.af/media/forza-mirror/LicencePlates_1.0.0.zip",
    sha256: "06838b99c8ac0373bfc6fd1bc07c647299e0e70cd7a2e7dab7260eb7e02ce09a",
    size: 121478371,
    dll: "LicencePlates/plugins/PlateLight.dll",
    dll_sha256: "d7083b2b4c0b93bffec8f664506f78b6d95bfa8055976db2639a3bf42c391086",
    files: &[(
        "LicencePlates/plugins/PlateLight.dll",
        "mods/Forza Horizon 2/LicencePlates/plugins/PlateLight.dll",
    )],
    file_sha256: &[(
        "mods/Forza Horizon 2/LicencePlates/plugins/PlateLight.dll",
        "d7083b2b4c0b93bffec8f664506f78b6d95bfa8055976db2639a3bf42c391086",
    )],
    registry: "",
};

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

/// The in-game Guide's Xbox 360 theme sounds (guide/src/sfx.h): the 360 Guide's own, from system update 2.0.17559 (xam's hudbkgnd, UI
/// skin and notify, hud's GuideMain and QuickLaunch), decoded from XMA to 16-bit PCM WAV at 44.1 kHz. Microsoft's files, never in the
/// repo: on the FH2MP mirror, by name -> (SHA-256, size), the same pins as FH2MP's launcher (feature/guide-360-sounds,
/// constants.GUIDE_360). The 360 pack Encore caches has 15 of them in another decode and no btn_focusG.wav, so these are their own.
pub const GUIDE_360_BASE: &str = "https://forza.scuffed.af/media/forza-mirror/guide-360/";
pub const GUIDE_360_DIR: &str = "data/bin/guide-360";
pub const GUIDE_360: &[(&str, &str, u64)] = &[
    ("BladeOpen.wav", "5815171d3cdfa81f1324219173b03945950da4146e361c76ce85e8d49058d204", 96326),
    (
        "BladeSwitch_1.wav",
        "62bb8aee5a04c7f99d9261d333a5d5c044ac6b6ce7766542f97bafd2072e25be",
        30710,
    ),
    (
        "BladeSwitch_2.wav",
        "f1e1f0c2ca92246aee0107ff54a8cd7931b27b7276cf1f25b82177a65dfde7ba",
        29412,
    ),
    (
        "BladeSwitch_3.wav",
        "b3b9793717b1e7c71aacce09e698bce1d53001c065ccf8e4d39dbb3e6ccd3a5b",
        28170,
    ),
    (
        "BladeSwitch_4.wav",
        "48b1cbe24d9883ae646ea28dddf584faae8e6a5ae637358046584d9325e36897",
        26802,
    ),
    ("HUD_close.wav", "25d609c636197edec8dabb140a804793f11f95eedc2e9a891bca34753bcd03aa", 63942),
    ("HUD_open.wav", "c0e8bf04a6a2b67961226869cd6df825cc86b6f16efa633b513b4d5833becda7", 122524),
    (
        "NotifyPopup.wav",
        "2a853b05ed3540605683eb70a5c40f99739b8c2c7f80b4ffe60c3f36bf7f165c",
        45908,
    ),
    (
        "btn_InactiveFocus.wav",
        "f138eb3ea33c8c32b8a98e932a77e27e1d97203f1f4480e19e9692b762a2e3e5",
        1980,
    ),
    (
        "btn_InactiveSelect.wav",
        "373523a865018b3e37e74c975e268282873b4210af5ecca552d69a4931eeef98",
        14156,
    ),
    ("btn_backG.wav", "e268aececc2de6fa3d8cb309a95b9ec12acf3c3d1b21c528b8f9680d2bb2273c", 5574),
    (
        "btn_focusG.wav",
        "aecf7b5c336c4edfae39c24374a1d693061a02599b3a38685470ed18e03036ae",
        11494,
    ),
    (
        "btn_selectG.wav",
        "02fa2ee73c252e86255ed18a435b17e5d7d4ccd49a0347662afc2832e2ec7993",
        4774,
    ),
    (
        "tab_Switch.wav",
        "37a60c23a73c89ce57ed9daa939492ea4e7b7be25885de0db86f73f206dd3f91",
        81894,
    ),
    ("vk_Focus.wav", "2df982e34235a380b976787a8a0440b0afdde06e2fddebcaa4bdbc9696543fb8", 41388),
    ("vk_Select.wav", "f7dcad7d6d08ddcc4019c4f5105b91dbb04b8a15b5bc1c1172e1203f245e1707", 45206),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pin_is_complete() {
        for p in ALL.into_iter().chain([&POLICE_LIGHTBARS, &LICENCE_PLATES]) {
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

    /// The Guide reads the 360 sounds by these names (guide/src/sfx.cpp sfx_file): all 16, each pinned once.
    #[test]
    fn the_guides_360_sounds_are_the_ones_it_reads() {
        let sfx = include_str!("../../../guide/src/sfx.cpp");
        let names: Vec<&str> = GUIDE_360.iter().map(|(n, _, _)| *n).collect();
        assert_eq!(names.len(), 16);
        for (n, h, size) in GUIDE_360 {
            assert!(sfx.contains(&format!("\"{n}\"")), "{n} is not a file the Guide reads");
            assert!(h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()) && *size > 44, "{n}");
            assert_eq!(names.iter().filter(|x| *x == n).count(), 1, "{n}");
        }
        assert!(GUIDE_360_BASE.starts_with(MIRROR_BASE) && GUIDE_360_BASE.ends_with('/'));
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
