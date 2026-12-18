use wow_ui_sim::lua_api::WowLuaEnv;
use wow_ui_sim::texture::TextureManager;

#[test]
fn missing_creature_icon_uses_blizzard_boss_button_default() {
    let env = WowLuaEnv::new().expect("Failed to create Lua environment");

    let uses_default: bool = env
        .eval(
            r#"
            local bossImage = select(5, EJ_GetCreatureInfo(1, 2773))
                or "Interface\\EncounterJournal\\UI-EJ-BOSS-Default"
            return bossImage == "Interface\\EncounterJournal\\UI-EJ-BOSS-Default"
            "#,
        )
        .expect("boss icon fallback probe should run");

    assert!(
        uses_default,
        "Blizzard boss buttons rely on nil, not 0, to fall back to the default boss icon"
    );
}

#[test]
fn creature_icon_file_data_ids_still_round_trip_when_present() {
    let env = WowLuaEnv::new().expect("Failed to create Lua environment");

    let icon_file_id: i64 = env
        .eval("return select(5, EJ_GetCreatureInfo(1, 2583))")
        .expect("creature icon probe should run");

    assert_eq!(
        icon_file_id, 5_907_251,
        "non-zero Encounter Journal creature icon fileDataIDs must still be returned"
    );
}

#[test]
fn magisters_terrace_creature_icon_file_data_ids_round_trip() {
    let env = WowLuaEnv::new().expect("Failed to create Lua environment");

    let ids: Vec<i64> = env
        .eval(
            r#"
            local ids = {}
            for _, encounterID in ipairs({2659, 2660, 2661, 2662}) do
                local iconFileID = select(5, EJ_GetCreatureInfo(1, encounterID))
                table.insert(ids, iconFileID)
            end
            return ids
            "#,
        )
        .expect("Magisters' Terrace creature icon probe should run");

    assert_eq!(ids, vec![7_433_976, 7_372_494, 7_372_512, 7_372_491]);
}

#[cfg(all(feature = "client-wowforever", feature = "casc"))]
#[path = "common/bounded_process.rs"]
mod bounded_process;

const PORTRAITS: [u32; 4] = [7_433_976, 7_372_494, 7_372_512, 7_372_491];

#[test]
fn magisters_terrace_boss_portraits_load_from_file_data_ids() {
    // These are Retail bosses. Forever does not ship the corresponding CASC
    // payloads. Exercise the extracted-art loader against the real listfile.
    #[cfg(all(feature = "client-wowforever", feature = "casc"))]
    if std::env::var_os("WOW_SIM_PORTRAIT_FIXTURE").is_none() {
        return run_with_extracted_portraits();
    }

    let mut textures = TextureManager::new();
    for file_data_id in PORTRAITS {
        let path = wow_ui_sim::manifest_interface_data::get_texture_path(file_data_id)
            .unwrap_or_else(|| panic!("missing manifest path for {file_data_id}"));
        let wow_path = format!("Interface\\{}", path.replace('/', "\\"));
        assert_eq!(
            wow_ui_sim::limited_listfile::lookup_texture_path(&wow_path),
            Some(file_data_id)
        );
        let loaded = textures.load(&wow_path).unwrap_or_else(|| {
            panic!("missing boss portrait texture {file_data_id} at {wow_path}")
        });
        #[cfg(all(feature = "client-wowforever", feature = "casc"))]
        assert_eq!(
            &loaded.pixels[..4],
            &(file_data_id | 0xff000000).to_le_bytes()
        );
        assert!(loaded.width > 0 && loaded.height > 0);
    }
}

#[cfg(all(feature = "client-wowforever", feature = "casc"))]
fn run_with_extracted_portraits() {
    use std::{fs, process::Command};
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("Data/data")).unwrap();
    let art = wow_ui_sim::paths::blizzard_interface_art_root_for_install_root(root.path()).unwrap();
    for id in PORTRAITS {
        let name = wow_ui_sim::limited_listfile::lookup_filename(id).expect("bundled portrait");
        let file = art.join(name).with_extension("webp");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba((id | 0xff000000).to_le_bytes()))
            .save(file)
            .unwrap();
    }
    let output = bounded_process::output(90, Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "encounter_journal_creature_icons::magisters_terrace_boss_portraits_load_from_file_data_ids", "--nocapture"])
        .env("WOW_SIM_PORTRAIT_FIXTURE", "1")
        .env("WOW_INSTALL_PATH", root.path())
        .env("WOW_SIM_CASC", "0")).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}
