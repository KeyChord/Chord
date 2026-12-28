use anyhow::{Context, Result, bail};
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::{fs, io::ErrorKind, path::Path};

pub fn is_installed(destination: &Path, executable: &Path) -> Result<bool> {
    #[cfg(windows)]
    return Ok(
        fs::read_to_string(destination).is_ok_and(|value| value == command_script(executable))
    );
    #[cfg(unix)]
    match fs::read_link(destination) {
        Ok(target) => Ok(target == executable),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidInput) => {
            Ok(false)
        }
        Err(error) => Err(error).context("Could not inspect the command line installation"),
    }
}

pub fn install(executable: &Path, destination: &Path) -> Result<()> {
    if is_installed(destination, executable)? {
        return Ok(());
    }
    // Include dangling symlinks in the conflict check. Never replace another installation.
    match fs::symlink_metadata(destination) {
        Ok(_) => bail!(
            "{} already exists. Move or remove it before installing this version of Chord.",
            destination.display()
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = destination
        .parent()
        .context("Missing installation directory")?;
    #[cfg(unix)]
    match fs::create_dir_all(parent)
        .and_then(|()| std::os::unix::fs::symlink(executable, destination))
    {
        Ok(()) => return Ok(()),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {}
        Err(error) => return Err(error).context("Could not install the command line tool"),
    }

    #[cfg(windows)]
    {
        fs::create_dir_all(parent)?;
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        return file
            .write_all(command_script(executable).as_bytes())
            .context("Could not install the command line tool");
    }
    #[cfg(target_os = "linux")]
    bail!("Permission denied installing {}", destination.display());
    #[cfg(target_os = "macos")]
    install_with_administrator_access(executable, destination, parent)
}

/// An AppImage runs from a mount that goes away when it quits, so its command is the AppImage file.
#[cfg(target_os = "linux")]
pub fn installed_executable(executable: PathBuf, env: &tauri::Env) -> PathBuf {
    match (&env.appimage, &env.appdir) {
        // Both are inherited, so a Chord started from another program's AppImage has them too.
        (Some(app_image), Some(mount)) if executable.starts_with(mount) => app_image.into(),
        _ => executable,
    }
}

#[cfg(windows)]
fn command_script(executable: &Path) -> String {
    let path = executable.to_string_lossy().replace('%', "%%");
    if path.is_ascii() {
        return format!("@echo off\r\n\"{path}\" %*\r\n");
    }
    // cmd.exe reads each line in the console's code page. The path needs UTF-8, but Chord must run
    // in the original code page, which stays set in the terminal afterwards.
    [
        "@echo off",
        "setlocal",
        "for /f \"tokens=2 delims=:.\" %%c in ('chcp') do set \"chord_code_page=%%c\"",
        "chcp 65001 >nul",
        &format!("set \"chord_executable={path}\""),
        "chcp %chord_code_page% >nul",
        "endlocal & \"%chord_executable%\" %*",
        "",
    ]
    .join("\r\n")
}

#[cfg(target_os = "macos")]
fn install_with_administrator_access(
    executable: &Path,
    destination: &Path,
    parent: &Path,
) -> Result<()> {
    // AppleScript receives the shell command as an argument, with every path shell-quoted.
    let quote = |path: &Path| -> Result<String> {
        Ok(shlex::try_quote(
            path.to_str()
                .context("Installation path is not valid UTF-8")?,
        )?
        .into_owned())
    };
    let destination = quote(destination)?;
    let command = format!(
        "/bin/mkdir -p {} && test ! -e {destination} && test ! -L {destination} && /bin/ln -sh {} {destination}",
        quote(parent)?,
        quote(executable)?,
    );
    let output = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv\ndo shell script (item 1 of argv) with administrator privileges\nend run",
            &command,
        ])
        .output()
        .context("Could not request administrator access")?;
    if !output.status.success() {
        bail!(
            "Could not install the command line tool: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn installs_the_app_image_rather_than_its_mount() {
        let mut env = tauri::Env::default();
        env.appimage = Some("/home/me/Chord.AppImage".into());
        env.appdir = Some("/tmp/.mount_ChordAbc".into());
        assert_eq!(
            installed_executable("/tmp/.mount_ChordAbc/usr/bin/chord".into(), &env),
            Path::new("/home/me/Chord.AppImage")
        );
        assert_eq!(
            installed_executable("/usr/bin/chord".into(), &env),
            Path::new("/usr/bin/chord"),
            "the AppImage is another program's"
        );
    }

    #[cfg(windows)]
    #[test]
    fn runs_an_executable_in_a_non_ascii_folder() {
        let root = std::env::temp_dir().join(format!("chord-cli-José-日本-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let executable = root.join("chord.exe");
        let system = std::env::var_os("SystemRoot").unwrap();
        fs::copy(
            Path::new(&system).join("System32/hostname.exe"),
            &executable,
        )
        .unwrap();
        let destination = root.join("bin/chord.cmd");
        install(&executable, &destination).unwrap();
        assert!(is_installed(&destination, &executable).unwrap());
        let output = std::process::Command::new(&destination).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(!output.stdout.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn installs_idempotently_and_preserves_conflicts() {
        let root = std::env::temp_dir().join(format!("chord-cli-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let executable = root.join("Chord Dev's executable");
        fs::write(&executable, "app").unwrap();
        let destination = root.join("bin/chordd");
        assert!(!is_installed(&destination, &executable).unwrap());
        install(&executable, &destination).unwrap();
        install(&executable, &destination).unwrap();
        assert!(is_installed(&destination, &executable).unwrap());
        fs::remove_file(&destination).unwrap();
        fs::write(&destination, "existing command").unwrap();
        assert!(install(&executable, &destination).is_err());
        assert_eq!(
            fs::read_to_string(&destination).unwrap(),
            "existing command"
        );
        fs::remove_file(&destination).unwrap();
        std::os::unix::fs::symlink(root.join("missing"), &destination).unwrap();
        assert!(install(&executable, &destination).is_err());
        assert_eq!(fs::read_link(&destination).unwrap(), root.join("missing"));
        fs::remove_dir_all(root).unwrap();
    }
}
