use crate::app::permissions::AppPermissions;

pub(crate) const APP_STATE_STORE_PATH: &str = "app-state.json";

/// What Start at Login passes to Chord. On macOS the process it starts hands over to
/// an application (see `login_launch`), which gets `LOGIN_APPLICATION_ARGUMENT`.
pub const AUTOSTART_ARGUMENT: &str = "--autostart";
pub const LOGIN_APPLICATION_ARGUMENT: &str = "--started-at-login";

/// Whether these are the arguments of a launch made by Start at Login.
pub fn is_autostart_arguments<A: AsRef<std::ffi::OsStr>>(
    arguments: impl IntoIterator<Item = A>,
) -> bool {
    arguments.into_iter().any(|argument| {
        let argument = argument.as_ref();
        argument == AUTOSTART_ARGUMENT || argument == LOGIN_APPLICATION_ARGUMENT
    })
}

pub fn is_autostart_launch() -> bool {
    is_autostart_arguments(std::env::args_os())
}

/// Whether launching should open the settings window. Opening Chord always does, except when
/// Start at Login opened it. A chord run from the command line isn't someone opening Chord, so
/// it only does when they have yet to finish setup or grant its permission.
pub fn should_open_window_on_launch(
    has_startup_command: bool,
    is_onboarding_complete: bool,
) -> bool {
    !is_autostart_launch()
        && (!has_startup_command
            || !is_onboarding_complete
            || !AppPermissions::check_now().accessibility)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_both_arguments_of_a_start_at_login_launch() {
        assert!(is_autostart_arguments(["chord", "--autostart"]));
        assert!(is_autostart_arguments(["chord", "--started-at-login"]));
        assert!(!is_autostart_arguments(["chord"]));
        assert!(!is_autostart_arguments([
            "chord",
            "__app-chord",
            "--autostart-ish"
        ]));
    }
}
