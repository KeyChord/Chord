use crate::app::AppHandleExt;
use crate::constants::{QUIT_MENU_ID, RELOAD_CONFIGS_MENU_ID, SETTINGS_MENU_ID};
use crate::models::{
    ActivationKeys, BuiltinChordKind, CORE_CHORD_PACKAGE, ChordAction, ChordTrigger, Key,
};
use anyhow::{Context, Result};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{AnyThread, msg_send, sel};
use objc2_app_kit::{
    NSBaselineOffsetAttributeName, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSForegroundColorAttributeName, NSLigatureAttributeName, NSMenu, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSStringDrawing, NSTextAlignment, NSTextTab,
};
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{CGDataProvider, CGFont};
use objc2_core_text::CTFont;
use objc2_foundation::{
    NSArray, NSDictionary, NSMutableAttributedString, NSNumber, NSRange, NSString,
};
use tauri::menu::{ContextMenu, Menu};
use tauri::{AppHandle, Wry};

const SYMBOL_FONT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../src/assets/chord-symbols/ChordSymbols.ttf"
));
const SHORTCUT_FONT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../src/assets/openmono/OpenMono-Medium.woff2"
));

const CAPS_SPACE_GLYPH: &str = "\u{E000}";
const SHORTCUT_GAP: f64 = 24.0;

fn font_from_bytes(bytes: &'static [u8], size: f64) -> Option<Retained<NSFont>> {
    let data = CFData::from_static_bytes(bytes);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    let graphics_font = CGFont::with_data_provider(&provider)?;
    let font = unsafe { CTFont::with_graphics_font(&graphics_font, size, std::ptr::null(), None) };
    // CTFont is toll-free bridged to NSFont. Transfer ownership of the retained font.
    unsafe { Retained::from_raw(CFRetained::into_raw(font).as_ptr().cast()) }
}

pub(super) fn add_chord_shortcuts(handle: &AppHandle, menu: &Menu<Wry>) -> Result<()> {
    let core = handle
        .app_state()
        .chord_package_manager()
        .get_package_by_name(CORE_CHORD_PACKAGE)
        .context("Chord's core package wasn't loaded")?;
    let items = menu.items()?;
    let shortcuts = items
        .iter()
        .map(|item| {
            let command = match item.id().as_ref() {
                SETTINGS_MENU_ID => BuiltinChordKind::Settings,
                RELOAD_CONFIGS_MENU_ID => BuiltinChordKind::Reload,
                QUIT_MENU_ID => BuiltinChordKind::Quit,
                _ => return None,
            };
            core.global_chords.iter().find_map(|reference| {
                let chord = &reference.chord;
                match (chord.actions.first(), &chord.trigger) {
                    (Some(ChordAction::Builtin(action)), ChordTrigger::Keys(keys))
                        if action.command == command =>
                    {
                        Key::serialize_sequence(keys)
                    }
                    _ => None,
                }
            })
        })
        .collect();

    let activation = handle.app_state().settings().activation_keys();
    let menu = menu.clone();
    handle.run_on_main_thread(move || {
        if let Err(error) = label_menu(&menu, shortcuts, activation) {
            log::warn!("Failed to label Chord's menu bar shortcuts: {error:#}");
        }
    })?;
    Ok(())
}

fn label_menu(
    menu: &impl ContextMenu,
    shortcuts: Vec<Option<String>>,
    activation: ActivationKeys,
) -> Result<()> {
    let pointer = menu.inner_context().ns_menu().cast::<NSMenu>();
    // The Tauri menu owns its AppKit menu. We only access it on the main thread.
    let native = unsafe { pointer.as_ref() }.context("Tauri returned no AppKit tray menu")?;
    let items = native.itemArray();
    anyhow::ensure!(
        items.len() == shortcuts.len(),
        "AppKit tray item count changed"
    );

    let title_font = NSFont::menuFontOfSize(0.0);
    let glyph_size = title_font.pointSize() * 1.18;
    let glyph_font =
        font_from_bytes(SYMBOL_FONT, glyph_size).context("Couldn't load Chord Symbols")?;
    let shortcut_font =
        font_from_bytes(SHORTCUT_FONT, title_font.pointSize()).unwrap_or_else(|| {
            log::warn!("Couldn't load OpenMono for Chord's menu bar shortcuts");
            NSFont::monospacedSystemFontOfSize_weight(title_font.pointSize(), unsafe {
                NSFontWeightMedium
            })
        });
    let title_attributes: Retained<NSDictionary<_, AnyObject>> =
        NSDictionary::from_slices(&[unsafe { NSFontAttributeName }], &[&title_font]);
    let no_ligatures = NSNumber::new_i32(0);
    let shortcut_attributes: Retained<NSDictionary<_, AnyObject>> = NSDictionary::from_slices(
        &[unsafe { NSFontAttributeName }, unsafe {
            NSLigatureAttributeName
        }],
        &[&shortcut_font, &no_ligatures],
    );
    let activation_label = activation.label();
    let default_keys = activation == ActivationKeys::default();
    let prefix = if default_keys {
        CAPS_SPACE_GLYPH
    } else {
        &activation_label
    };
    let widest_title = items
        .iter()
        .map(|item| unsafe {
            item.title()
                .sizeWithAttributes(Some(&title_attributes))
                .width
        })
        .fold(0.0, f64::max);
    let widest_shortcut = shortcuts
        .iter()
        .flatten()
        .map(|sequence| unsafe {
            if default_keys {
                // The activation glyph has a one-em advance in Chord Symbols.
                glyph_size
                    + NSString::from_str(&format!(" {sequence}"))
                        .sizeWithAttributes(Some(&shortcut_attributes))
                        .width
            } else {
                NSString::from_str(&format!("{prefix} {sequence}"))
                    .sizeWithAttributes(Some(&shortcut_attributes))
                    .width
            }
        })
        .fold(0.0, f64::max);
    let style = NSMutableParagraphStyle::new();
    let tab = unsafe {
        NSTextTab::initWithTextAlignment_location_options(
            NSTextTab::alloc(),
            NSTextAlignment::Right,
            (widest_title + SHORTCUT_GAP + widest_shortcut).ceil(),
            &NSDictionary::new(),
        )
    };
    style.setTabStops(Some(&NSArray::from_retained_slice(&[tab])));

    let color = NSColor::secondaryLabelColor();
    let baseline = NSNumber::new_f64((shortcut_font.capHeight() - glyph_size * 0.9) / 2.0);
    let attributes: Retained<NSDictionary<_, AnyObject>> = NSDictionary::from_slices(
        &[unsafe { NSFontAttributeName }, unsafe {
            NSParagraphStyleAttributeName
        }],
        &[&title_font, &style],
    );
    for (item, sequence) in items.iter().zip(shortcuts) {
        let Some(sequence) = sequence else {
            continue;
        };
        let title = item.title().to_string();
        let label = NSString::from_str(&format!("{title}\t{prefix} {sequence}"));
        let attributed = unsafe {
            NSMutableAttributedString::initWithString_attributes(
                NSMutableAttributedString::alloc(),
                &label,
                Some(&attributes),
            )
        };
        let glyph_index = title.encode_utf16().count() + 1;
        let glyph_range = NSRange::new(glyph_index, 1);
        let suffix_range = NSRange::new(glyph_index, attributed.length() - glyph_index);
        unsafe {
            attributed.addAttributes_range(&shortcut_attributes, suffix_range);
            if default_keys {
                attributed.addAttribute_value_range(NSFontAttributeName, &glyph_font, glyph_range);
                attributed.addAttribute_value_range(
                    NSBaselineOffsetAttributeName,
                    &baseline,
                    glyph_range,
                );
            }
            attributed.addAttribute_value_range(
                NSForegroundColorAttributeName,
                &color,
                suffix_range,
            );
        }
        item.setAttributedTitle(Some(&attributed));

        let spoken = NSString::from_str(&format!("{title}, {activation_label}, then {sequence}"));
        if item.respondsToSelector(sel!(setAccessibilityLabel:)) {
            let _: () = unsafe { msg_send![&*item, setAccessibilityLabel: &*spoken] };
        }
    }
    Ok(())
}
