//! App launch / terminate callbacks registered from JS through the `chord` module.

use crate::app::desktop_app::ObservedApp;
use anyhow::Result;
use rbun::Persistent;
use rbun::prelude::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_CALLBACK_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static APP_LIFECYCLE_CALLBACKS: RefCell<AppLifecycleCallbacks> =
        RefCell::new(AppLifecycleCallbacks::default());
}

#[derive(Default)]
struct AppLifecycleCallbacks {
    launch: Vec<AppLifecycleCallbackEntry>,
    terminate: Vec<AppLifecycleCallbackEntry>,
}

#[derive(Clone)]
struct AppLifecycleCallbackEntry {
    id: u64,
    bundle_id: String,
    callback: Persistent<Function<'static>>,
}

/// Whether the package in this worker listens for apps launching or quitting.
pub fn has_callbacks() -> bool {
    APP_LIFECYCLE_CALLBACKS.with(|callbacks| {
        let callbacks = callbacks.borrow();
        !callbacks.launch.is_empty() || !callbacks.terminate.is_empty()
    })
}

pub fn register_app_launch_handler<'js>(
    ctx: Ctx<'js>,
    bundle_id: String,
    callback: Function<'js>,
) -> rbun::Result<()> {
    let id = NEXT_CALLBACK_ID.fetch_add(1, Ordering::SeqCst);

    APP_LIFECYCLE_CALLBACKS.with(|callbacks| {
        callbacks
            .borrow_mut()
            .launch
            .push(AppLifecycleCallbackEntry {
                id,
                bundle_id,
                callback: Persistent::save(&ctx, callback),
            });
    });

    Ok(())
}

pub fn register_app_terminate_handler<'js>(
    ctx: Ctx<'js>,
    bundle_id: String,
    callback: Function<'js>,
) -> rbun::Result<Function<'js>> {
    let id = NEXT_CALLBACK_ID.fetch_add(1, Ordering::SeqCst);

    APP_LIFECYCLE_CALLBACKS.with(|callbacks| {
        callbacks
            .borrow_mut()
            .terminate
            .push(AppLifecycleCallbackEntry {
                id,
                bundle_id,
                callback: Persistent::save(&ctx, callback),
            });
    });

    Function::new(ctx.clone(), move || -> rbun::Result<()> {
        unregister_app_terminate_handler(id);
        Ok(())
    })?
    .with_name("off")
}

fn unregister_app_terminate_handler(id: u64) {
    APP_LIFECYCLE_CALLBACKS.with(|callbacks| {
        let mut callbacks = callbacks.borrow_mut();
        callbacks.terminate.retain(|entry| entry.id != id);
    });
}

/// Calls every callback for this app, also after one of them throws, and reports each that did.
pub async fn invoke_callbacks<'js>(ctx: Ctx<'js>, app: ObservedApp, launch: bool) -> Result<()> {
    let callbacks: Vec<_> = APP_LIFECYCLE_CALLBACKS.with(|callbacks| {
        let callbacks = callbacks.borrow();
        let callbacks = if launch {
            &callbacks.launch
        } else {
            &callbacks.terminate
        };
        callbacks
            .iter()
            .filter(|entry| entry.bundle_id == app.bundle_id)
            .map(|entry| entry.callback.clone())
            .collect()
    });

    let mut failures = Vec::new();
    for callback in callbacks {
        let called = async {
            let js_app = rbun::serde::to_value(ctx.clone(), app.clone())
                .or_throw_msg(&ctx, "failed to describe the app")?;
            let result: Value<'js> = callback.restore(&ctx)?.call((js_app,))?;
            if let Some(promise) = result.into_promise() {
                promise.into_future::<Value<'js>>().await?;
            }
            Ok::<_, rbun::Error>(())
        };
        if let Err(error) = called.await {
            failures.push(super::format_js_error(&ctx, error));
        }
    }
    anyhow::ensure!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
