use crate::api::{Api, ApiImpl};
use crate::app::AppHandleExt;
use crate::setup::setup;
use crate::tauri_app::lock_file::AppLockFile;
use parking_lot::deadlock;
use std::thread;
use std::time::Duration;
use tauri::{Manager, RunEvent};
#[cfg(target_os = "macos")]
use tauri_nspanel::tauri_panel;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_log::{Target, TargetKind};

#[cfg(target_os = "macos")]
pub mod dev_runtime;

mod api;
mod app;
#[cfg_attr(not(target_os = "macos"), path = "bun_js/portable.rs")]
mod bun_js;
mod constants;
mod default_packages;
#[cfg(not(target_os = "macos"))]
mod desktop_platform;
pub mod git;
mod json_store;
mod logging;
mod mode;
mod models;
pub mod native_input;
#[cfg(target_os = "macos")]
pub mod native_key;
mod panic_guard;
mod process;
mod scheduling;
mod setup;
mod state;
mod tauri_app;

pub use tauri_app::*;

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(IndicatorPanel {
        config: {
            can_become_key_window: false,
            can_become_main_window: false,
            accepts_first_responder: false,
            becomes_key_only_if_needed: false,
            is_floating_panel: true,
            hides_on_deactivate: false
        }
    })
}

#[cfg_attr(mobile, tauri_app::mobile_entry_point)]
pub fn run() {
    run_app();
}

pub fn run_app() {
    run_app_with_cli_command(None);
}

pub fn run_app_with_chord(sequence: String) {
    run_app_with_cli_command(Some(tauri_app::scripting::CliAppCommand::Chord(sequence)));
}

fn run_app_with_cli_command(startup_command: Option<tauri_app::scripting::CliAppCommand>) {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;

        let bt = std::backtrace::Backtrace::force_capture();

        // Deliberately fallible: `eprintln!` panics if stderr is broken (closed terminal,
        // EPIPE/EBADF), and panicking inside the panic hook aborts the process.
        let mut stderr = std::io::stderr();
        let _ = writeln!(stderr, "PANIC: {info}");
        let _ = writeln!(stderr, "{bt}");

        // Logging from inside the panic hook must never itself panic: a second
        // panic while unwinding the first aborts the process (SIGABRT). Even with
        // an infallible stdout target, a custom `Dispatch` target or a future
        // logger change could panic, so contain it here as well.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            log::error!("PANIC: {info}");
            log::error!("{bt}");
        }));
    }));

    // Before anything touches the async runtime or macOS decides Chord is idle.
    #[cfg(target_os = "macos")]
    {
        install_async_runtime();
        scheduling::stay_responsive_in_background();
    }

    // https://github.com/Narsil/rdev/issues/165#issuecomment-2907684547
    #[cfg(target_os = "macos")]
    rdev::set_is_main_thread(false);

    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(10));
            let deadlocks = deadlock::check_deadlock();
            if deadlocks.is_empty() {
                continue;
            }

            log::warn!("{} deadlocks detected", deadlocks.len());
            for (i, threads) in deadlocks.iter().enumerate() {
                log::warn!("Deadlock #{}", i);
                for t in threads {
                    log::warn!("Thread Id {:#?}", t.thread_id());
                    log::warn!("{:#?}", t.backtrace());
                }
            }
        }
    });

    logging::initialize_early();

    let log_plugin = tauri_plugin_log::Builder::new()
        // The plugin's own limit is 40 kB, at which it deletes the file: a few minutes of
        // chords would push out what a bug report needs.
        .max_file_size(2 * 1024 * 1024)
        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(3))
        .clear_targets()
        .level(log::LevelFilter::Trace)
        .filter(logging::enabled)
        .format(|out, message, record| {
            let message = logging::bounded_message(message);
            out.finish(format_args!(
                "[{}] {}:{} - {}",
                record.level(),
                record
                    .file()
                    .and_then(|f| {
                        let path = std::path::Path::new(f);
                        let file_name = path.file_name()?.to_str()?;
                        let parent = path.parent()?.file_name()?.to_str()?;
                        Some(format!("{}/{}", parent, file_name))
                    })
                    .unwrap_or_else(|| "unknown".to_string()),
                record.line().unwrap_or(0),
                message
            ))
        })
        .targets([
            logging::history_target(),
            logging::stdout_target(),
            // Only the file carries the time: the other targets show entries live.
            Target::new(TargetKind::LogDir {
                file_name: Some("chords".into()),
            })
            .format(|out, message, _record| {
                let now = tauri_plugin_log::TimezoneStrategy::UseLocal.get_now();
                out.finish(format_args!(
                    "{}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {}",
                    now.year(),
                    u8::from(now.month()),
                    now.day(),
                    now.hour(),
                    now.minute(),
                    now.second(),
                    now.millisecond(),
                    message
                ))
            }),
            logging::webview_target(),
        ])
        .build();

    let api = ApiImpl::default();
    let api_handler = api.clone().into_handler();

    #[cfg(debug_assertions)]
    api::export_bindings(api::BINDINGS_PATH.as_ref())
        .expect("failed to export TauRPC TypeScript bindings");

    let context = tauri::generate_context!();
    #[cfg(target_os = "macos")]
    let dev_launch = if tauri_app::dev_instance::should_replace(
        &context.config().identifier,
        startup_command.is_some(),
    ) {
        Some(
            tauri_app::dev_instance::LaunchGuard::acquire(&context.config().identifier)
                .expect("failed to replace previous development instance"),
        )
    } else {
        None
    };

    let has_startup_command = startup_command.is_some();
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder
        .plugin(tauri_nspanel::init())
        .plugin(tauri_plugin_user_input::init());
    let app = builder
        .invoke_handler(taurpc::create_ipc_handler(api_handler))
        .menu(|handle| tauri_app::menu::build_app_menu(handle))
        .on_menu_event(|handle, event| {
            tauri_app::menu::handle_menu_event(handle, &event);
        })
        .plugin(log_plugin)
        .plugin(tauri_plugin_single_instance::init(|handle, args, _cwd| {
            // Start at Login found Chord already running: nothing to open.
            if tauri_app::startup::is_autostart_arguments(&args) {
                return;
            }
            if let Some(command) = tauri_app::scripting::cli_app_command_from_args(&args) {
                if let Err(error) = tauri_app::scripting::handle_cli_app_command(handle, command) {
                    log::error!("Failed to handle command from another Chord instance: {error:#}");
                    tauri_app::play_failure_sound(handle);
                }
                return;
            }

            let settings = handle.app_state().settings();
            if let Err(error) = settings.ui.open() {
                log::error!("Failed to show settings window for existing instance: {error}");
            }
        }))
        .plugin({
            #[cfg(target_os = "macos")]
            {
                tauri_plugin_autostart::Builder::new()
                    .macos_launcher(tauri_plugin_autostart::MacosLauncher::LaunchAgent)
                    .args(["--autostart"])
                    .build()
            }
            #[cfg(not(target_os = "macos"))]
            {
                tauri_plugin_autostart::Builder::new()
                    .args(["--autostart"])
                    .build()
            }
        })
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            api.set_handle(app.handle().clone());
            {
                use tauri::Manager;
                app.manage(json_store::JsonStores::new(app.path().app_data_dir()?));
            }
            if let Err(error) = logging::initialize(app.handle()) {
                log::warn!("Failed to initialize runtime log level: {error:#}");
            }
            if let Err(e) = setup(app) {
                log::error!("Failed to set up app:\n{:#?}", e);
                app.dialog()
                    .message(format!("Failed to start Chord:\n\n{e}"))
                    .title("Startup Error")
                    .blocking_show();

                #[cfg(target_os = "macos")]
                let _ = dev_runtime::publish_exit(1);
                std::process::exit(1);
            }

            if let Some(command) = startup_command.clone() {
                if let Err(error) =
                    tauri_app::scripting::handle_cli_app_command(app.handle(), command)
                {
                    log::error!("Failed to handle startup Chord command: {error:#}");
                    tauri_app::play_failure_sound(app.handle());
                }
            }

            Ok(())
        })
        .build(context)
        .expect("error while running tauri_app application");

    #[cfg(target_os = "macos")]
    if let Some(guard) = dev_launch {
        guard
            .wait_until_listening()
            .expect("failed to initialize development instance");
    }

    #[cfg(target_os = "macos")]
    let mut exit_code = 0;
    // A link that starts Chord arrives before `Ready`, so before setup has made the app state
    // and installed the handler that later links go to.
    #[cfg(target_os = "macos")]
    let mut launch_urls = Vec::<String>::new();
    app.run(move |handle, event| {
        #[cfg(target_os = "macos")]
        if let RunEvent::Opened { urls } = &event {
            launch_urls.extend(urls.iter().map(ToString::to_string));
        }

        // Only once launching has finished can macOS make Chord the active app. Before that the
        // window opens behind whichever app launched it, and clicks on it do not register.
        if let RunEvent::Ready = event {
            let settings = handle.app_state().settings();
            if !settings.is_onboarding_complete() {
                app::settings::install_location::eject_installer();
            }
            if tauri_app::startup::should_open_window_on_launch(
                has_startup_command,
                settings.is_onboarding_complete(),
            ) {
                if let Err(error) = settings.ui.open() {
                    log::error!("Failed to show settings window on launch: {error:#}");
                }
            }
            #[cfg(target_os = "macos")]
            for url in launch_urls.drain(..) {
                if let Err(error) = tauri_app::scripting::handle_url(&url) {
                    log::error!("Failed to handle chord URL {url:?}: {error:#}");
                }
            }
        }

        #[cfg(target_os = "macos")]
        if let RunEvent::ExitRequested {
            code: Some(code), ..
        } = &event
        {
            exit_code = *code;
        }
        if let RunEvent::Exit = event {
            if let Err(error) = handle.app_state().chord_mode_manager().stop_loops() {
                log::error!("Failed to stop chord loops on exit: {error:#}");
            }
            handle.app_state().keyboard().release_input();
            bun_js::package_worker::shutdown_all();
            #[cfg(target_os = "macos")]
            if let Err(error) = dev_runtime::publish_exit(exit_code) {
                log::error!("Failed to publish development app exit status: {error:#}");
            }
            if let Err(error) = handle.state::<AppLockFile>().cleanup() {
                log::error!("Failed to remove app lock file on exit: {error}");
            }
        }

        #[cfg(target_os = "macos")]
        if let RunEvent::Reopen { .. } = event {
            let settings = handle.app_state().settings();
            if let Err(error) = settings.ui.open() {
                log::error!("Failed to show settings window after dock reopen: {error}");
            }
        }
    });
}

/// Gives Tauri an async runtime whose threads run at user-interactive priority. They
/// carry out each chord once its keys are in: press its shortcut, type its text,
/// start its command, pass its handler to a package worker. Tauri's own runtime
/// leaves them at the default priority, level with any batch job on the machine.
#[cfg(target_os = "macos")]
fn install_async_runtime() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .on_thread_start(|| {
            scheduling::raise_current_thread(scheduling::ThreadPriority::Interactive);
        })
        .build()
        .expect("failed to build the async runtime");
    tauri::async_runtime::set(runtime.handle().clone());
    // Tauri keeps only the handle; the runtime has to outlive every task it is given.
    std::mem::forget(runtime);
}

/// Becomes a helper process of Bun if this process was started as one.
#[cfg(target_os = "macos")]
pub fn run_bun_helper() {
    rbun::run_internal_process_mode();
}

/// Runs a script to its end and returns its exit code.
pub async fn run_script_with_args(
    path: impl AsRef<std::path::Path>,
    args: Vec<String>,
) -> anyhow::Result<i32> {
    bun_js::run_standalone_module_with_args(path.as_ref(), args).await
}

pub async fn run_script_export(
    path: impl AsRef<std::path::Path>,
    export_name: impl Into<String>,
    args: Vec<String>,
) -> anyhow::Result<i32> {
    bun_js::run_standalone_export(path.as_ref(), export_name.into(), args).await
}

/// Internal launchd agent that removes Chord's Caps key mapping if Chord dies holding it.
#[cfg(target_os = "macos")]
pub fn run_caps_guardian(state: &std::path::Path) -> anyhow::Result<()> {
    app::keyboard::caps_guardian::run(state)
}

/// Internal package subprocess entry; callers must provide the parent's private IPC endpoint.
#[cfg(target_os = "macos")]
pub async fn run_package_worker(address: String, token: String) -> anyhow::Result<()> {
    // Before the package's threads ask for their priority: with no `NSApplication`,
    // nothing else lifts the cap macOS puts on a process Chord starts.
    scheduling::take_application_role();
    // What the package starts (`open`, a command-line tool) is part of the chord too.
    scheduling::give_children_application_role();
    bun_js::package_worker::serve(address, token).await
}

/// Raises a package worker's main thread, where every call into a native add-on's
/// main-actor code runs, to the priority of the thread that runs the handler. Call on
/// the main thread. Left at the default, it was level with any batch job on the
/// machine: measured in a worker on a busy Mac, raising it and Bun's helper threads
/// took a Raycast state read from 0.83 ms to 0.67 ms at the 95th percentile.
#[cfg(target_os = "macos")]
pub fn raise_package_worker_main_thread() {
    scheduling::raise_current_thread(scheduling::ThreadPriority::Initiated);
}

pub fn shell_cli(source: &str) -> anyhow::Result<std::process::ExitStatus> {
    Ok(process::shell_command(source).into_std().status()?)
}

#[cfg(windows)]
pub fn attach_console() {
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}
