//! The badge on the app's icon (the Dock on macOS), which mods set with
//! `setBadge`: only the app's own process can draw it. Other platforms keep
//! no badge for now; the call is accepted and does nothing there.

use std::cell::RefCell;

thread_local! {
    static SHOWN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Shows `text` on the app icon; `None` or blank clears it. Runs on the UI thread.
pub fn set(text: Option<&str>) {
    let text = text.map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    let changed = SHOWN.with_borrow_mut(|shown| {
        if *shown == text {
            return false;
        }
        shown.clone_from(&text);
        true
    });
    if changed {
        platform::set(text.as_deref());
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, class, msg_send};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    pub fn set(text: Option<&str>) {
        let Some(mtm) = MainThreadMarker::new() else {
            tracing::warn!("setBadge off the main thread");
            return;
        };
        let tile = NSApplication::sharedApplication(mtm).dockTile();
        tile.setBadgeLabel(text.map(NSString::from_str).as_deref());
    }

    /// A build run as a bare file has no bundle to take its icon from, and the Dock
    /// shows it as "exec". It gets an icon while it runs: one for the person's own
    /// Herdr, another for a copy on its own home (`HERDR_APP_HOME`), such as a test.
    pub fn icon_without_bundle() {
        let bundled = std::env::current_exe()
            .is_ok_and(|exe| exe.ancestors().any(|dir| dir.extension().is_some_and(|ext| ext == "app")));
        let Some(mtm) = MainThreadMarker::new().filter(|_| !bundled) else { return };
        let copy = std::env::var_os("HERDR_APP_HOME").is_some_and(|home| !home.is_empty());
        let png: &'static [u8] = if copy {
            include_bytes!("../assets/icons/local/test.png")
        } else {
            include_bytes!("../assets/icons/local/live.png")
        };
        // Safety: AppKit's documented signatures, on the main thread; NSData copies the bytes.
        unsafe {
            let data: Retained<AnyObject> =
                msg_send![class!(NSData), dataWithBytes: png.as_ptr().cast::<std::ffi::c_void>(), length: png.len()];
            let image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
            let image: Option<Retained<AnyObject>> = msg_send![image, initWithData: &*data];
            let Some(image) = image else {
                tracing::warn!("the Dock icon could not be read");
                return;
            };
            let _: () = msg_send![&*NSApplication::sharedApplication(mtm), setApplicationIconImage: &*image];
        }
    }
}

#[cfg(target_os = "macos")]
pub use platform::icon_without_bundle;

#[cfg(not(target_os = "macos"))]
mod platform {
    pub fn set(_text: Option<&str>) {}
}
