//! See-through windows that lie on the desktop, under every other window.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Desk;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::Desk;

/// One widget's window.
pub type Id = u32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The left button went down and up without moving, at this point of the window.
    Click(Id, i32, i32),
    /// The right button.
    Menu(Id, i32, i32),
    /// The widget was dragged, and its corner is now here.
    Moved(Id, i32, i32),
    /// The window was covered and has to be drawn again.
    Lost(Id),
    /// The computer is shutting down, or the window was closed from outside.
    Quit,
}

/// A press that moves less than this is a click.
const STILL: i32 = 4;

/// Follows the left button: a drag moves the window, anything else is a click.
#[derive(Clone, Copy)]
struct Drag {
    id: Id,
    /// Where the pointer went down, on the screen.
    from: (i32, i32),
    /// Where the window was.
    corner: (i32, i32),
    moving: bool,
}

impl Drag {
    /// The window's new corner, once this is really a drag.
    fn to(&mut self, x: i32, y: i32) -> Option<(i32, i32)> {
        let (dx, dy) = (x - self.from.0, y - self.from.1);
        self.moving |= dx.abs().max(dy.abs()) >= STILL;
        self.moving.then_some((self.corner.0 + dx, self.corner.1 + dy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shaky_click_is_not_a_drag() {
        let mut d = Drag {
            id: 1,
            from: (100, 100),
            corner: (10, 20),
            moving: false,
        };
        assert_eq!(d.to(102, 99), None);
        assert_eq!(d.to(110, 100), Some((20, 20)));
        assert_eq!(d.to(101, 100), Some((11, 20)), "once it moves, it follows the pointer");
    }
}
