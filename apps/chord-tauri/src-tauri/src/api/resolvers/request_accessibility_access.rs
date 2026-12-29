use super::open_accessibility_settings::open_accessibility_settings;
use crate::api::ApiImpl;
use crate::app::permissions::{must_be_added_by_hand, request_accessibility_prompt_sync};

/// Shows only macOS's own prompt, whose button then opens the right page of System Settings.
/// Opening the page as well would stack the prompt on top of the page it is asking you to open.
/// Where macOS shows no prompt, this opens the page.
pub async fn request_accessibility_access(api: ApiImpl) {
    if must_be_added_by_hand() {
        return open_accessibility_settings(api).await;
    }
    if let Ok(handle) = api.handle() {
        if let Err(error) = request_accessibility_prompt_sync(&handle) {
            log::error!("Accessibility prompt failed: {error:#}");
        }
    }
}
