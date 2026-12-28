use nice_plug_egui::baseview::WindowContext;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use x11rb::{
    CURRENT_TIME,
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask, KeyButMask, PropMode},
    wrapper::ConnectionExt as _,
    xcb_ffi::XCBConnection,
};

x11rb::atom_manager! {
    Atoms: Cookies {
        _MOTIF_WM_HINTS,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
        _NET_WM_MOVERESIZE,
    }
}

enum Request {
    Configure { pinned: bool },
    Move,
}

pub(super) fn configure(window: &WindowContext, pinned: bool) {
    let _ = send(window, Request::Configure { pinned });
}

pub(super) fn drag(window: &WindowContext) {
    let _ = send(window, Request::Move);
}

fn send(window: &WindowContext, request: Request) -> Option<()> {
    let handle = window.platform_handle();
    let RawWindowHandle::Xcb(surface) = handle.window_handle().ok()?.as_raw() else {
        return None;
    };
    let RawDisplayHandle::Xcb(display) = handle.display_handle().ok()?.as_raw() else {
        return None;
    };
    let id = surface.window.get();
    let raw = display.connection?;
    // SAFETY: baseview's platform handle keeps its XCB connection alive until this
    // local wrapper drops. Passing false leaves ownership with baseview.
    let conn = unsafe { XCBConnection::from_raw_xcb_connection(raw.as_ptr(), false) }.ok()?;
    let root = conn
        .setup()
        .roots
        .get(usize::try_from(display.screen).ok()?)?
        .root;
    let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
    let (kind, data) = match request {
        Request::Configure { pinned } => {
            const DECORATIONS: u32 = 1 << 1;
            let hints = atoms._MOTIF_WM_HINTS;
            conn.change_property32(
                PropMode::REPLACE,
                id,
                hints,
                hints,
                &[DECORATIONS, 0, 0, 0, 0],
            )
            .ok()?;
            (
                atoms._NET_WM_STATE,
                [u32::from(pinned), atoms._NET_WM_STATE_ABOVE, 0, 1, 0],
            )
        }
        Request::Move => {
            const MOVE: u32 = 8;
            let pointer = conn.query_pointer(id).ok()?.reply().ok()?;
            if !pointer.same_screen || !pointer.mask.contains(KeyButMask::BUTTON1) {
                return None;
            }
            conn.ungrab_pointer(CURRENT_TIME).ok()?;
            (
                atoms._NET_WM_MOVERESIZE,
                [pointer.root_x as u32, pointer.root_y as u32, MOVE, 1, 1],
            )
        }
    };
    let event = ClientMessageEvent::new(32, id, kind, data);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    conn.send_event(false, root, mask, event).ok()?;
    conn.flush().ok()
}
