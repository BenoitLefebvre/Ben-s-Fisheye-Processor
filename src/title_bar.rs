//! On a Mac, the app's bar is also the window's title bar: macOS draws only the
//! close, minimise and zoom buttons over it.

use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSToolbar, NSView, NSWindow, NSWindowButton, NSWindowToolbarStyle};

pub struct TitleBar {
    window: Retained<NSWindow>,
    toolbar: Retained<NSToolbar>,
}

impl TitleBar {
    /// Gives the window an empty toolbar: it makes the title bar as high as the
    /// app's bar, so macOS centres the buttons in it.
    pub fn new(window: &impl HasWindowHandle) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the handle holds the window's live NSView, and this is the main thread.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let window = view.window()?;
        let toolbar = NSToolbar::init(NSToolbar::alloc(main));
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        window.setToolbar(Some(&toolbar));
        Some(Self { window, toolbar })
    }

    /// Width taken by the buttons, from the window's left border. In full screen
    /// they are hidden, and so is the toolbar, which would cover the app's bar.
    pub fn buttons_width(&self, full_screen: bool) -> f32 {
        if self.toolbar.isVisible() == full_screen {
            self.toolbar.setVisible(!full_screen);
        }
        if full_screen {
            return 0.0;
        }
        self.window.standardWindowButton(NSWindowButton::ZoomButton).map_or(0.0, |button| {
            let frame = button.convertRect_toView(button.bounds(), None);
            (frame.origin.x + frame.size.width) as f32
        })
    }
}
