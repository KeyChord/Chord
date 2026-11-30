//! Start at Login, on macOS.
//!
//! Start at Login installs a launch agent that runs Chord's executable, and macOS
//! treats what a launch agent runs as a background job, not an application. It caps
//! every thread of such a process, and of each process that one starts, at priority
//! 20, below ordinary work at 31: measured, a thread there wakes up to 8 ms late on a
//! busy machine where an application's wakes within 0.04 ms, and the Hint Panel took
//! 290 to 950 ms to paint where an application's took 45 to 70 ms. Nothing the
//! process does afterwards lifts the cap (see `scheduling`).
//!
//! So the process the launch agent starts only asks macOS to open Chord the way the
//! Finder would, and exits.

use super::startup::LOGIN_APPLICATION_ARGUMENT;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Opens Chord as an application, told that it was started at login. Returns whether
/// macOS took the request; the caller then exits. `false` means this executable is
/// not inside an app bundle (a development build) or macOS refused, and the caller
/// runs Chord itself: held back, but working.
pub fn reopen_as_application() -> bool {
    let bundle = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .ok()
        .and_then(|executable| enclosing_bundle(&executable));
    let Some(bundle) = bundle else {
        return false;
    };
    match open_command(&bundle).status() {
        Ok(status) if status.success() => true,
        Ok(status) => {
            eprintln!("Could not reopen Chord as an application: open exited with {status}");
            false
        }
        Err(error) => {
            eprintln!("Could not reopen Chord as an application: {error}");
            false
        }
    }
}

fn open_command(bundle: &Path) -> Command {
    let mut command = Command::new("/usr/bin/open");
    command
        // Behind the other apps, and as a launch of its own: without `-n`, a Chord
        // that macOS has already reopened would be brought forward instead.
        .args(["-g", "-n", "-a"])
        .arg(bundle)
        .args(["--args", LOGIN_APPLICATION_ARGUMENT]);
    command
}

/// The app bundle whose `Contents/MacOS` holds `executable`.
fn enclosing_bundle(executable: &Path) -> Option<PathBuf> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_bundle_around_its_executable() {
        assert_eq!(
            enclosing_bundle(Path::new("/Applications/Chord.app/Contents/MacOS/chord")),
            Some(PathBuf::from("/Applications/Chord.app"))
        );
        assert_eq!(
            enclosing_bundle(Path::new(
                "/Users/me/My Apps/Chord (Development).app/Contents/MacOS/chord"
            )),
            Some(PathBuf::from("/Users/me/My Apps/Chord (Development).app"))
        );
    }

    #[test]
    fn a_bare_executable_has_no_bundle() {
        for executable in [
            "/Users/me/Chord/target/debug/chord",
            "/usr/local/bin/chord",
            "/Applications/Chord.app/Contents/Resources/chord",
            "/Applications/Chord/Contents/MacOS/chord",
            "chord",
        ] {
            assert_eq!(
                enclosing_bundle(Path::new(executable)),
                None,
                "{executable}"
            );
        }
    }

    /// Asks macOS to open a stand-in bundle and reads back how it was started. Opens
    /// an app, so it only runs when asked for: `cargo test -- --ignored login_launch`.
    #[test]
    #[ignore = "launches an app through LaunchServices"]
    fn macos_opens_the_bundle_as_an_application_with_the_login_argument() {
        use std::io::{BufRead, BufReader};
        use std::os::fd::AsRawFd;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::PermissionsExt;

        let directory =
            std::env::temp_dir().join(format!("chord-login-launch-{}", uuid::Uuid::new_v4()));
        let bundle = directory.join("Login Stand-in.app");
        let macos = bundle.join("Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::write(
            bundle.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.leonsilicon.chord.test.login-stand-in</string>
<key>CFBundleExecutable</key><string>stand-in</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>"#,
        )
        .unwrap();
        // The stand-in reports through a pipe, so the test waits on it without polling.
        let report = directory.join("report");
        let report_path = std::ffi::CString::new(report.as_os_str().as_bytes()).unwrap();
        // SAFETY: a valid, NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(report_path.as_ptr(), 0o600) }, 0);
        // Opened for writing as well, so opening does not wait for the stand-in.
        let pipe = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&report)
            .unwrap();
        let executable = macos.join("stand-in");
        std::fs::write(
            &executable,
            format!(
                "#!/bin/sh\necho \"$XPC_SERVICE_NAME $*\" > '{}'\n",
                report.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(enclosing_bundle(&executable), Some(bundle.clone()));

        assert!(open_command(&bundle).status().unwrap().success());
        let mut ready = libc::pollfd {
            fd: pipe.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one live descriptor entry.
        let woke = unsafe { libc::poll(&mut ready, 1, 30_000) };
        assert_eq!(woke, 1, "the stand-in never started");
        let mut reported = String::new();
        BufReader::new(pipe).read_line(&mut reported).unwrap();
        let _ = std::fs::remove_dir_all(&directory);

        // macOS names what it starts as an application `application.<bundle id>.…`.
        assert!(
            reported.starts_with("application.com.leonsilicon.chord.test.login-stand-in."),
            "{reported}"
        );
        assert!(
            reported.trim_end().ends_with(" --started-at-login"),
            "{reported}"
        );
    }

    #[test]
    fn opens_the_bundle_in_the_background_as_a_login_launch() {
        let command = open_command(Path::new("/Applications/Chord.app"));
        assert_eq!(command.get_program(), "/usr/bin/open");
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(
            arguments,
            [
                "-g",
                "-n",
                "-a",
                "/Applications/Chord.app",
                "--args",
                "--started-at-login"
            ]
        );
    }
}
