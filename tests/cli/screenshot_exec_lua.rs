use std::fs;
use std::process::Command;

#[path = "../common/bounded_process.rs"]
mod bounded_process;

#[test]
fn screenshot_requires_successful_exec_lua_before_writing() {
    let temp = tempfile::tempdir().unwrap();
    let image = temp.path().join("frame.png");
    let script = temp.path().join("scenario.lua");
    let wtf = temp.path().join("import-WTF");
    fs::create_dir(&wtf).unwrap();
    let run = |source: &str| {
        bounded_process::output(
            120,
            Command::new(env!("CARGO_BIN_EXE_wow-sim"))
                .current_dir(temp.path())
                .env("WOW_SIM_NO_SOUND", "1")
                .env("WOW_SIM_NO_ERROR_DIALOG", "1")
                .env("WOW_SIM_WTF_PATH", &wtf)
                .env_remove("WOW_SIM_WTF_CHARACTER")
                .env_remove("WOW_SIM_WTF_ACCOUNT")
                .env_remove("WOW_SIM_WTF_REALM")
                .args([
                    "--no-addons",
                    "--no-saved-vars",
                    "--allow-ui-version-mismatch",
                ])
                .arg("--session-wtf-path")
                .arg(temp.path().join("WTF"))
                .args([
                    "--exec-lua",
                    source,
                    "screenshot",
                    "--png",
                    "--width",
                    "64",
                    "--height",
                    "48",
                    "-o",
                ])
                .arg(&image),
        )
        .unwrap()
    };

    let source = "@scenario.lua";
    let missing = run(source);
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("[exec-lua] Failed to read scenario.lua")
    );
    assert!(!image.exists());

    let success = run("assert(UIParent)");
    assert!(
        success.status.success(),
        "{}",
        String::from_utf8_lossy(&success.stderr)
    );
    assert_eq!(image::image_dimensions(&image).unwrap(), (64, 48));
    let original = b"previous screenshot output";
    fs::write(&image, original).unwrap();

    fs::write(&script, "assert(false, 'screenshot condition failed')").unwrap();
    let failure = run(source);
    assert_eq!(failure.status.code(), Some(1));
    let diagnostic = String::from_utf8_lossy(&failure.stderr);
    assert!(
        diagnostic
            .lines()
            .any(|line| line.starts_with("[exec-lua] error:")
                && line.contains("screenshot condition failed")),
        "{diagnostic}"
    );
    assert_eq!(fs::read(&image).unwrap().as_slice(), original);
}
