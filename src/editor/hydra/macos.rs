use nice_plug_egui::baseview::WindowContext;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSEventType, NSFloatingWindowLevel, NSNormalWindowLevel, NSWindow,
    NSWindowStyleMask,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

fn popup(window: &WindowContext) -> Option<Retained<NSWindow>> {
    let main = MainThreadMarker::new()?;
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let windows = NSApplication::sharedApplication(main).windows();
    windows.iter().find(|candidate| {
        candidate.contentView().is_some_and(|view| {
            std::ptr::eq(Retained::as_ptr(&view), handle.ns_view.as_ptr().cast())
        }) && candidate.parentWindow().is_none()
    })
}

pub(super) fn configure(window: &WindowContext, pinned: bool) {
    let Some(popup) = popup(window) else {
        return;
    };
    if popup.styleMask() != NSWindowStyleMask::Borderless {
        popup.setStyleMask(NSWindowStyleMask::Borderless);
        popup.setMovable(true);
    }
    popup.setHidesOnDeactivate(false);
    popup.setCanHide(!pinned);
    popup.setLevel(if pinned {
        NSFloatingWindowLevel
    } else {
        NSNormalWindowLevel
    });
}

pub(super) fn drag(window: &WindowContext) {
    if let Some(popup) = popup(window)
        && let Some(event) = popup.currentEvent()
        && event.windowNumber() == popup.windowNumber()
        && matches!(
            event.r#type(),
            NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged
        )
    {
        popup.performWindowDragWithEvent(&event);
    }
}
