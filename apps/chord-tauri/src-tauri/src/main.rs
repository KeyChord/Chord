// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use clap::{Parser, Subcommand, ValueHint};
use std::path::PathBuf;

mod cli_worker;

#[derive(Debug, Parser)]
#[command(name = "chord", about = "shortcuts reimagined")]
struct Cli {
    /// Passed by Start at Login. On macOS the process it starts only reopens Chord as
    /// an application, which gets `--started-at-login`; `is_autostart_launch` reads
    /// both to keep Settings closed.
    #[arg(long = "autostart", hide = true)]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    autostart: bool,
    #[arg(long = "started-at-login", hide = true)]
    _started_at_login: bool,
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run a JavaScript/TypeScript file with Chord's embedded Bun runtime.
    #[command(visible_alias = "js", trailing_var_arg = true)]
    Bun {
        #[arg(value_name = "SCRIPT", value_hint = ValueHint::FilePath)]
        script: PathBuf,
        #[arg(value_name = "ARG", allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Execute a chord sequence in the running Chord app.
    Chord {
        #[arg(value_name = "SEQUENCE", allow_hyphen_values = true)]
        sequence: String,
    },
    /// Run a shell command as a Chord child process.
    Exec {
        #[arg(value_name = "COMMAND", allow_hyphen_values = true)]
        command: String,
    },
    /// Call an exported function of a JavaScript/TypeScript file.
    #[command(trailing_var_arg = true)]
    Run {
        #[arg(value_name = "FILE", value_hint = ValueHint::FilePath)]
        file: PathBuf,
        #[arg(value_name = "EXPORT")]
        export: String,
        #[arg(value_name = "ARG", allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Internal output-discarding wrapper used by runSudoCommand.
    #[command(name = "__elevated-exec", hide = true, trailing_var_arg = true)]
    ElevatedExec {
        #[arg(value_name = "ENCODED_ARG", allow_hyphen_values = true, num_args = 1..)]
        encoded_args: Vec<String>,
    },
    /// Internal launchd agent that restores the Caps key if Chord crashes.
    #[command(name = "__caps-guardian", hide = true)]
    CapsGuardian {
        #[arg(long)]
        state: PathBuf,
    },
    /// Internal crash-isolated package runtime.
    #[command(name = "__package-worker", hide = true)]
    #[cfg(target_os = "macos")]
    PackageWorker { address: String, token: String },
    /// Internal detached app launch used for chord execution.
    #[command(name = "__app-chord", hide = true)]
    AppChord {
        #[arg(value_name = "SEQUENCE", allow_hyphen_values = true)]
        sequence: String,
    },
    /// Open the Chord UI.
    Ui,
    /// Open Chord's settings.
    #[command(aliases = ["open-settings", "show-settings"])]
    Settings,
    /// Reload Chord's configuration files.
    #[command(name = "reload-configs", alias = "reload-config")]
    ReloadConfigs,
    /// Treat an otherwise unknown command as a chord sequence.
    #[command(external_subcommand)]
    Sequence(Vec<String>),
}

fn main() {
    // Bun starts this executable again for its own helpers, such as the browser of
    // `Bun.WebView`. This doesn't return in one of those.
    #[cfg(target_os = "macos")]
    chords_lib::run_bun_helper();

    // launchd runs the guardian from wherever the app was; it must not join a
    // development snapshot's log streams or hold its runtime lease.
    #[cfg(target_os = "macos")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == "__caps-guardian")
    {
        if let Some(Commands::CapsGuardian { state }) = Cli::parse().command {
            exit_on_error(chords_lib::run_caps_guardian(&state));
        }
        return;
    }

    #[cfg(target_os = "macos")]
    if let Err(error) = chords_lib::dev_runtime::initialize_stdio() {
        eprintln!("Failed to connect development log streams: {error:#}");
        std::process::exit(1);
    }
    #[cfg(windows)]
    if std::env::args_os().len() > 1 {
        chords_lib::attach_console();
    }
    let cli = Cli::parse();

    #[cfg(target_os = "linux")]
    if cli.command.is_some() {
        exit_on_error(return_to_caller_directory());
    }

    // macOS holds back whatever a launch agent runs, so that process hands over to an
    // application and is done.
    #[cfg(target_os = "macos")]
    if cli.autostart
        && cli.command.is_none()
        && chords_lib::login_launch::reopen_as_application()
    {
        return;
    }

    #[cfg(target_os = "macos")]
    let _runtime_lease = match chords_lib::dev_runtime::acquire(matches!(
        &cli.command,
        None | Some(Commands::AppChord { .. })
    )) {
        Ok(lease) => lease,
        Err(error) => {
            eprintln!("Failed to acquire development runtime lease: {error:#}");
            std::process::exit(1);
        }
    };

    // Recover the PATH a GUI launch does not inherit (Finder/Dock give an app a minimal
    // `/usr/bin:/bin:/usr/sbin:/sbin`). `fix_path_env` does that by running `$SHELL -ilc env`,
    // and `-i` sources the user's interactive rc file — commonly hundreds of milliseconds.
    // A CLI invocation already has the right PATH: it was started from that very shell. So pay
    // the cost only when launching the app.
    #[cfg(target_os = "macos")]
    if cli.command.is_none() {
        let _ = fix_path_env::fix();
    }

    match cli.command {
        #[cfg(target_os = "macos")]
        Some(Commands::PackageWorker { address, token }) => {
            exit_on_error(cli_worker::run_package(move || async move {
                chords_lib::run_package_worker(address, token).await
            }));
        }
        Some(Commands::Bun { script, args }) => {
            exit_with(run_cli(script, args));
        }
        Some(Commands::Chord { sequence }) => {
            exit_on_error(dispatch_chord(sequence));
        }
        Some(Commands::Exec { command }) => {
            exit_with(run_shell_cli(command));
        }
        Some(Commands::Run { file, export, args }) => {
            exit_with(run_export_cli(file, export, args));
        }
        Some(Commands::CapsGuardian { .. }) => {
            exit_on_error(Err(anyhow::anyhow!("the Caps guardian runs only on macOS")));
        }
        Some(Commands::ElevatedExec { encoded_args }) => {
            exit_on_error(run_elevated_exec(encoded_args));
        }
        Some(Commands::AppChord { sequence }) => {
            chords_lib::run_app_with_chord(sequence);
        }
        Some(Commands::Ui) => {
            exit_on_error(forward_app_command("ui"));
        }
        Some(Commands::Settings) => {
            exit_on_error(forward_app_command("settings"));
        }
        Some(Commands::ReloadConfigs) => {
            exit_on_error(forward_app_command("reload-configs"));
        }
        Some(Commands::Sequence(arguments)) => match arguments.as_slice() {
            [sequence] => exit_on_error(dispatch_chord(sequence.clone())),
            _ => exit_on_error(Err(anyhow::anyhow!(
                "a shorthand chord must be a single sequence"
            ))),
        },
        None => chords_lib::run_app(),
    }
}

/// An AppImage starts Chord in the `usr` folder of its mount and names the folder it was run from
/// in `OWD`. Anywhere else, the variables are inherited from the AppImage of a parent process.
#[cfg(target_os = "linux")]
fn return_to_caller_directory() -> anyhow::Result<()> {
    if let (Some(mount), Some(caller)) = (std::env::var_os("APPDIR"), std::env::var_os("OWD"))
        && std::env::current_dir().is_ok_and(|current| current == PathBuf::from(mount).join("usr"))
    {
        std::env::set_current_dir(caller)?;
    }
    Ok(())
}

fn dispatch_chord(sequence: String) -> anyhow::Result<()> {
    let executable = std::env::current_exe()?;
    let mut command = std::process::Command::new(executable);
    command
        .arg("__app-chord")
        .arg(sequence)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn()?;
    Ok(())
}

fn exit_on_error(result: anyhow::Result<()>) {
    if let Err(error) = result {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}

/// Ends with the exit code of what was run, as a shell does.
fn exit_with(result: anyhow::Result<i32>) {
    match result {
        Ok(0) => {}
        Ok(code) => std::process::exit(code),
        Err(error) => exit_on_error(Err(error)),
    }
}

fn run_shell_cli(command: String) -> anyhow::Result<i32> {
    let status = chords_lib::shell_cli(&command)?;
    status
        .code()
        .ok_or_else(|| anyhow::anyhow!("shell command was stopped: {status}"))
}

fn run_elevated_exec(encoded_args: Vec<String>) -> anyhow::Result<()> {
    let mut arguments = encoded_args
        .into_iter()
        .map(|argument| decode_elevated_argument(&argument));
    let program = arguments
        .next()
        .transpose()?
        .ok_or_else(|| anyhow::anyhow!("missing elevated program"))?;
    let arguments = arguments.collect::<anyhow::Result<Vec<_>>>()?;
    let status = std::process::Command::new(program)
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        anyhow::bail!("elevated command exited with status {status}");
    }
    Ok(())
}

fn decode_elevated_argument(encoded: &str) -> anyhow::Result<String> {
    let encoded = encoded
        .strip_prefix('x')
        .ok_or_else(|| anyhow::anyhow!("invalid elevated argument"))?;
    if encoded.len() % 2 != 0 {
        anyhow::bail!("invalid elevated argument");
    }
    let bytes = encoded
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair)?;
            Ok(u8::from_str_radix(pair, 16)?)
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(String::from_utf8(bytes)?)
}

#[cfg(target_os = "macos")]
fn forward_app_command(command: &str) -> anyhow::Result<()> {
    let url = format!("chord:{command}");
    let status = std::process::Command::new("open")
        .arg("--background")
        .arg(&url)
        .status()?;
    if !status.success() {
        anyhow::bail!("failed to open {url}");
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn forward_app_command(_command: &str) -> anyhow::Result<()> {
    anyhow::bail!("Chord app commands are currently supported only on macOS")
}

fn run_cli(script: PathBuf, args: Vec<String>) -> anyhow::Result<i32> {
    cli_worker::run(move || async move { chords_lib::run_script_with_args(script, args).await })
}

fn run_export_cli(file: PathBuf, export: String, args: Vec<String>) -> anyhow::Result<i32> {
    cli_worker::run(move || async move { chords_lib::run_script_export(file, export, args).await })
}

#[cfg(test)]
mod tests {
    use super::{Cli, Commands, decode_elevated_argument};
    use clap::Parser;

    #[test]
    fn start_at_login_launches_the_app() {
        let cli = Cli::try_parse_from(["chord", "--autostart"]).unwrap();
        assert!(cli.command.is_none());
        assert!(cli.autostart);
        // What the launch agent's process passes to the application it opens, which
        // must not hand over a second time.
        let cli = Cli::try_parse_from(["chord", "--started-at-login"]).unwrap();
        assert!(cli.command.is_none());
        assert!(!cli.autostart);
    }

    #[test]
    fn parses_bun_script_arguments() {
        for command in ["bun", "js"] {
            let cli =
                Cli::try_parse_from(["chord", command, "script.ts", "--flag", "value"]).unwrap();
            let Some(Commands::Bun { script, args }) = cli.command else {
                panic!("expected bun command");
            };
            assert_eq!(script.to_string_lossy(), "script.ts");
            assert_eq!(args, ["--flag", "value"]);
        }
    }

    #[test]
    fn parses_run_export_arguments() {
        let cli = Cli::try_parse_from(["chord", "run", "my script.ts", "main", "--flag", "value"])
            .unwrap();
        let Some(Commands::Run { file, export, args }) = cli.command else {
            panic!("expected run command");
        };
        assert_eq!(file.to_string_lossy(), "my script.ts");
        assert_eq!(export, "main");
        assert_eq!(args, ["--flag", "value"]);
        assert!(Cli::try_parse_from(["chord", "run", "script.ts"]).is_err());
    }

    #[test]
    fn parses_explicit_chord() {
        let cli = Cli::try_parse_from(["chord", "chord", "fq"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Commands::Chord { sequence }) if sequence == "fq"
        ));
    }

    #[test]
    fn parses_shell_command() {
        let cli = Cli::try_parse_from(["chord", "exec", "printf hello"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Commands::Exec { command }) if command == "printf hello"
        ));
    }

    #[test]
    fn parses_shorthand_chord() {
        let cli = Cli::try_parse_from(["chord", "fq"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Commands::Sequence(arguments)) if arguments == ["fq"]
        ));
    }

    #[test]
    fn parses_ui_command() {
        let cli = Cli::try_parse_from(["chord", "ui"]).unwrap();
        assert!(matches!(cli.command, Some(Commands::Ui)));
    }

    #[test]
    fn parses_and_decodes_elevated_helper_arguments() {
        let cli = Cli::try_parse_from(["chord", "__elevated-exec", "x2f62696e2f6563686f", "x6869"])
            .unwrap();
        let Some(Commands::ElevatedExec { encoded_args }) = cli.command else {
            panic!("expected elevated helper command");
        };
        assert_eq!(
            decode_elevated_argument(&encoded_args[0]).unwrap(),
            "/bin/echo"
        );
        assert_eq!(decode_elevated_argument(&encoded_args[1]).unwrap(), "hi");
    }
}
