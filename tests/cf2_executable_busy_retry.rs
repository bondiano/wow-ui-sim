//! Regression: a copied test executable must retry ETXTBSY on spawn.
#![cfg(unix)]

use std::fs;
use std::io;
use std::process::Command;

#[path = "common/executable_spawn.rs"]
mod executable_spawn;

#[test]
fn output_with_busy_retry_waits_for_open_write_descriptor() {
    let fixture = tempfile::tempdir().expect("create executable fixture");
    let executable = fixture.path().join("busy-child");
    fs::copy(std::env::current_exe().unwrap(), &executable)
        .expect("copy integration executable into fixture");

    let output = spawn_after_busy(&executable);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// Darwin permits executing a file with an open writer. Inject the same spawn
// error twice, then require a real successful exec of the copied binary.
#[cfg(target_os = "macos")]
fn spawn_after_busy(executable: &std::path::Path) -> std::process::Output {
    let mut attempts = 0;
    let output = executable_spawn::retry_busy(|| {
        attempts += 1;
        if attempts <= 2 {
            return Err(io::ErrorKind::ExecutableFileBusy.into());
        }
        executable_spawn::output_with_busy_retry(Command::new(executable).arg("--list"))
    })
    .expect("retry busy exec");
    assert_eq!(attempts, 3);
    output
}

#[cfg(not(target_os = "macos"))]
fn spawn_after_busy(executable: &std::path::Path) -> std::process::Output {
    use std::fs::OpenOptions;
    use std::thread;
    use std::time::Duration;

    // A write descriptor open in this process makes exec of the file fail.
    let writer = OpenOptions::new()
        .write(true)
        .open(executable)
        .expect("open copied executable for write");
    let error = Command::new(executable)
        .arg("--list")
        .output()
        .expect_err("an open write descriptor must block exec");
    assert_eq!(error.kind(), io::ErrorKind::ExecutableFileBusy);

    let child = executable.to_path_buf();
    let waiter = thread::spawn(move || {
        executable_spawn::output_with_busy_retry(Command::new(child).arg("--list"))
            .expect("spawn after the write descriptor is released")
    });
    thread::sleep(Duration::from_millis(400));
    drop(writer);

    waiter.join().expect("retry thread")
}
