//! The macOS window: glass behind the page, and a page that reaches up to the
//! three window buttons.
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained, runtime::AnyClass};
use objc2_app_kit::*;
use objc2_foundation::NSString;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Centre of the window buttons from the top, and where they end on the right.
/// Both in points of the window, which do not grow with the text.
pub const LIGHTS: [f32; 2] = [26., 80.];

/// The view that draws the page.
fn page(frame: &eframe::Frame) -> Option<Retained<NSView>> {
    let RawWindowHandle::AppKit(h) = frame.window_handle().ok()?.as_raw() else {
        return None;
    };
    // The frame keeps this NSView alive for the call.
    unsafe { Retained::retain(h.ns_view.as_ptr().cast()) }
}
/// An empty toolbar gives the title area the height that the sidebar needs. In
/// full screen it would lie over the page as a bar.
pub fn title_area(frame: &eframe::Frame, show: bool) {
    let mt = MainThreadMarker::new();
    let Some((mt, window)) = mt.zip(page(frame).and_then(|v| v.window())) else {
        return;
    };
    let bar = show.then(|| {
        let bar = NSToolbar::alloc(mt);
        NSToolbar::initWithIdentifier(bar, &NSString::from_str("main"))
    });
    window.setToolbar(bar.as_deref());
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    // The page has colours for a bright background only.
    let bright = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua });
    window.setAppearance(bright.as_deref());
}
/// Shows the desktop behind the page. Liquid glass needs macOS 26. It must be the
/// only layer, because it also bends an older material behind it.
pub fn backdrop(frame: &eframe::Frame, liquid: bool) -> Option<Retained<NSView>> {
    let mt = MainThreadMarker::new()?;
    let page = page(frame)?;
    // Inside the page it would blur the page itself, so it goes behind.
    let parent = unsafe { page.superview() }?;
    let all = parent.bounds();
    let sheet = if liquid && AnyClass::get(c"NSGlassEffectView").is_some() {
        let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mt), all);
        glass.setCornerRadius(16.);
        glass.into_super()
    } else {
        let blur = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mt), all);
        blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        blur.setMaterial(NSVisualEffectMaterial::Sidebar);
        blur.setState(NSVisualEffectState::Active);
        blur.into_super()
    };
    sheet.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    parent.addSubview_positioned_relativeTo(&sheet, NSWindowOrderingMode::Below, Some(&page));
    Some(sheet)
}
