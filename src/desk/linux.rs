use super::{Drag, Event, Id};
use crate::Result;
use std::{
    collections::HashMap,
    os::fd::AsRawFd,
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{Event as X, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

x11rb::atom_manager! {
    Names: NamesCookie {
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_UTILITY,
        _NET_WM_STATE,
        _NET_WM_STATE_BELOW,
        _NET_WM_STATE_STICKY,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_NAME,
        _NET_WORKAREA,
        _MOTIF_WM_HINTS,
        UTF8_STRING,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
    }
}

struct Pane {
    window: Window,
    at: (i32, i32),
    size: (u16, u16),
    shown: bool,
}

pub struct Desk {
    x: RustConnection,
    root: Window,
    screen: (i32, i32),
    visual: Visualid,
    colors: Colormap,
    pen: Gcontext,
    names: Names,
    panes: HashMap<Id, Pane>,
    next: Id,
    drag: Option<Drag>,
}

impl Desk {
    pub fn open() -> Result<Desk> {
        let (x, n) = x11rb::connect(None).map_err(|e| format!("no X11 screen was found ({e}). On Wayland, XWayland must be on"))?;
        let screen = &x.setup().roots[n];
        let (root, size) = (screen.root, (screen.width_in_pixels as i32, screen.height_in_pixels as i32));
        // Only a 32-bit visual has room for how see-through each point is.
        let visual = screen
            .allowed_depths
            .iter()
            .filter(|d| d.depth == 32)
            .flat_map(|d| &d.visuals)
            .find(|v| v.class == VisualClass::TRUE_COLOR && v.red_mask == 0xff_0000)
            .ok_or("this screen cannot show see-through windows")?
            .visual_id;
        let names = Names::new(&x)?.reply()?;
        let (colors, pen, small) = (x.generate_id()?, x.generate_id()?, x.generate_id()?);
        x.create_colormap(ColormapAlloc::NONE, colors, root, visual)?;
        // The pen must come from something as deep as the windows.
        x.create_pixmap(32, small, root, 1, 1)?;
        x.create_gc(pen, small, &CreateGCAux::new())?;
        x.free_pixmap(small)?;
        x.flush()?;
        Ok(Desk {
            root,
            screen: size,
            visual,
            colors,
            pen,
            names,
            panes: HashMap::new(),
            next: 1,
            drag: None,
            x,
        })
    }

    /// Read from Xft.dpi, where desktops write it.
    pub fn scale(&self) -> f32 {
        let text = self
            .x
            .get_property(false, self.root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16)
            .ok()
            .and_then(|c| c.reply().ok());
        let text = text.map(|r| String::from_utf8_lossy(&r.value).into_owned()).unwrap_or_default();
        let dpi = text.lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f32>().ok());
        (dpi.unwrap_or(96.0) / 96.0).clamp(1.0, 4.0)
    }

    pub fn room(&self) -> [i32; 4] {
        let area = self
            .x
            .get_property(false, self.root, self.names._NET_WORKAREA, AtomEnum::CARDINAL, 0, 4)
            .ok()
            .and_then(|c| c.reply().ok());
        let area: Vec<i32> = area.and_then(|r| r.value32().map(|v| v.map(|n| n as i32).collect())).unwrap_or_default();
        area.try_into().unwrap_or([0, 0, self.screen.0, self.screen.1])
    }

    pub fn add(&mut self, title: &str, x: i32, y: i32) -> Result<Id> {
        let window = self.x.generate_id()?;
        let look = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(self.colors)
            .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::BUTTON_MOTION);
        self.x.create_window(
            32,
            window,
            self.root,
            x as i16,
            y as i16,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            self.visual,
            &look,
        )?;
        let n = &self.names;
        let set = |name, kind, values: &[u32]| self.x.change_property32(PropMode::REPLACE, window, name, kind, values);
        set(n._NET_WM_WINDOW_TYPE, AtomEnum::ATOM.into(), &[n._NET_WM_WINDOW_TYPE_UTILITY])?;
        let state = [
            n._NET_WM_STATE_BELOW,
            n._NET_WM_STATE_STICKY,
            n._NET_WM_STATE_SKIP_TASKBAR,
            n._NET_WM_STATE_SKIP_PAGER,
        ];
        set(n._NET_WM_STATE, AtomEnum::ATOM.into(), &state)?;
        // No frame, in the old way that every window manager still reads.
        set(n._MOTIF_WM_HINTS, n._MOTIF_WM_HINTS, &[2, 0, 0, 0, 0])?;
        // "I chose this place", and "never give me the keyboard".
        set(
            AtomEnum::WM_NORMAL_HINTS.into(),
            AtomEnum::WM_SIZE_HINTS.into(),
            &[&[1u32, x as u32, y as u32][..], &[0; 15]].concat(),
        )?;
        set(AtomEnum::WM_HINTS.into(), AtomEnum::WM_HINTS.into(), &[1, 0, 0, 0, 0, 0, 0, 0, 0])?;
        set(n.WM_PROTOCOLS, AtomEnum::ATOM.into(), &[n.WM_DELETE_WINDOW])?;
        for name in [n._NET_WM_NAME, AtomEnum::WM_NAME.into()] {
            self.x.change_property8(PropMode::REPLACE, window, name, n.UTF8_STRING, title.as_bytes())?;
        }
        self.x
            .change_property8(PropMode::REPLACE, window, AtomEnum::WM_CLASS, AtomEnum::STRING, b"cubbyhole\0cubbyhole\0")?;
        let id = self.next;
        self.next += 1;
        self.panes.insert(
            id,
            Pane {
                window,
                at: (x, y),
                size: (1, 1),
                shown: false,
            },
        );
        Ok(id)
    }

    pub fn show(&mut self, id: Id, p: &Pixmap) -> Result<()> {
        let Some(pane) = self.panes.get_mut(&id) else { return Ok(()) };
        let size = (p.width() as u16, p.height() as u16);
        if pane.size != size {
            pane.size = size;
            self.x
                .configure_window(pane.window, &ConfigureWindowAux::new().width(p.width()).height(p.height()))?;
        }
        if !pane.shown {
            pane.shown = true;
            self.x.map_window(pane.window)?;
        }
        let bytes: Vec<u8> = p.pixels().iter().flat_map(|c| [c.blue(), c.green(), c.red(), c.alpha()]).collect();
        // One request has a largest size, so a big picture goes in strips.
        let row = p.width() as usize * 4;
        let rows = ((self.x.maximum_request_bytes() - 64) / row).clamp(1, 512);
        for (i, strip) in bytes.chunks(row * rows).enumerate() {
            let high = (strip.len() / row) as u16;
            self.x
                .put_image(ImageFormat::Z_PIXMAP, pane.window, self.pen, size.0, high, 0, (i * rows) as i16, 0, 32, strip)?;
        }
        self.x.flush()?;
        Ok(())
    }

    pub fn remove(&mut self, id: Id) {
        if let Some(p) = self.panes.remove(&id) {
            let _ = self.x.destroy_window(p.window);
            let _ = self.x.flush();
        }
    }

    fn id(&self, w: Window) -> Option<Id> {
        self.panes.iter().find(|p| p.1.window == w).map(|p| *p.0)
    }

    fn read(&mut self, e: X) -> Result<Option<Event>> {
        Ok(match e {
            X::Expose(e) if e.count == 0 => self.id(e.window).map(Event::Lost),
            X::ButtonPress(e) if e.detail == 1 => {
                if let Some(id) = self.id(e.event) {
                    // The window manager may have moved it, so ask where it is.
                    let at = self.x.translate_coordinates(e.event, self.root, 0, 0)?.reply()?;
                    let corner = (at.dst_x as i32, at.dst_y as i32);
                    self.drag = Some(Drag {
                        id,
                        from: (e.root_x as i32, e.root_y as i32),
                        corner,
                        moving: false,
                    });
                }
                None
            }
            X::MotionNotify(e) => {
                let to = self.drag.as_mut().and_then(|d| Some((d.id, d.to(e.root_x as i32, e.root_y as i32)?)));
                if let Some((id, (x, y))) = to
                    && let Some(p) = self.panes.get_mut(&id)
                {
                    p.at = (x, y);
                    self.x.configure_window(p.window, &ConfigureWindowAux::new().x(x).y(y))?;
                    self.x.flush()?;
                }
                None
            }
            X::ButtonRelease(e) if e.detail == 1 => self.drag.take().map(|d| match self.panes.get(&d.id) {
                Some(p) if d.moving => Event::Moved(d.id, p.at.0, p.at.1),
                _ => Event::Click(d.id, e.event_x as i32, e.event_y as i32),
            }),
            X::ButtonRelease(e) if e.detail == 3 => self.id(e.event).map(|id| Event::Menu(id, e.event_x as i32, e.event_y as i32)),
            X::ClientMessage(e) if e.data.as_data32()[0] == self.names.WM_DELETE_WINDOW => Some(Event::Quit),
            _ => None,
        })
    }

    pub fn wait(&mut self, most: Duration) -> Result<Option<Event>> {
        let end = Instant::now() + most;
        loop {
            while let Some(e) = self.x.poll_for_event()? {
                if let Some(e) = self.read(e)? {
                    return Ok(Some(e));
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            let mut fd = libc::pollfd {
                fd: self.x.stream().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid pollfd, and the count says one.
            unsafe { libc::poll(&mut fd, 1, left.as_millis().max(1) as i32) };
        }
    }
}
