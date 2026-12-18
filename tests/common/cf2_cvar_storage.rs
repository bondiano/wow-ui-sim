//! Each case owns an empty persistent store, shared only by its environments.
use std::process::Command;

#[path = "executable_spawn.rs"]
mod executable_spawn;

fn fixture_data_dir(root: &std::path::Path) -> std::path::PathBuf {
    if cfg!(target_os = "macos") {
        root.join("Library/Application Support")
    } else {
        root.join("data")
    }
}

pub fn run_isolated(selector: &str, body: impl FnOnce()) {
    let executable = std::env::current_exe().expect("locate integration executable");
    if executable
        .file_stem()
        .is_some_and(|name| name == "cf2-cvar-child")
    {
        let root = executable
            .parent()
            .expect("child fixture directory")
            .canonicalize()
            .expect("resolve child fixture directory");
        let data = fixture_data_dir(&root);
        assert_eq!(
            std::env::var_os("XDG_DATA_HOME").as_deref(),
            Some(data.as_os_str())
        );
        #[cfg(unix)]
        assert_eq!(
            wow_ui_sim::paths::default_session_wtf_path(),
            data.join("wow-sim")
        );
        body();
        return;
    }

    let output = run_fixture_case(selector, &executable);
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(
        output.status.success(),
        "isolated case {selector}: {}",
        output.status
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("running 1 test\n"),
        "isolated invocation must select exactly one test"
    );
}

fn run_fixture_case(selector: &str, executable: &std::path::Path) -> std::process::Output {
    let fixture = tempfile::tempdir().expect("create case-owned CVar fixture");
    let child = fixture
        .path()
        .join(format!("cf2-cvar-child{}", std::env::consts::EXE_SUFFIX));
    // Outside deps, production CVarStorage reopens the same file across environments.
    std::fs::copy(executable, &child).expect("copy integration executable into fixture");
    let root = fixture
        .path()
        .canonicalize()
        .expect("resolve fixture directory");
    let data = fixture_data_dir(&root);
    let storage = data.join("wow-sim");
    std::fs::create_dir_all(&storage).expect("create child-only CVar directory");
    std::fs::write(storage.join("cvars.json"), b"{}").expect("seed empty CVar overrides");
    #[cfg(all(target_os = "macos", feature = "client-wowforever"))]
    {
        let spells = wow_ui_sim::blizzard_ui_sync::forever_spells::cache_path().unwrap();
        let cache = root.join("Library/Caches/wow-ui-sim/spells/wowforever");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::copy(spells, cache.join("spells.json")).expect("copy pinned Forever spell data");
    }
    let mut command = Command::new(child);
    command
        .args([selector, "--exact", "--nocapture"])
        .env("XDG_DATA_HOME", data)
        .env_remove("CF2_TTS_ISOLATED_DATA_HOME");
    // macOS resolves local data through HOME, which also affects the UI cache.
    #[cfg(target_os = "macos")]
    command.env("HOME", root).env(
        "WOW_SIM_BLIZZARD_UI_CACHE_ROOT",
        wow_ui_sim::blizzard_ui_sync::default_cache_root_path().expect("resolve parent UI cache"),
    );
    executable_spawn::output_with_busy_retry(&mut command)
        .expect("run exact selector with case-owned storage")
}
