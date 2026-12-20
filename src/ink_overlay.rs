//! The live ink of the board's handwriting box (t-430), for `ink_ui` and
//! `ink_collect`.

use theo_drivers::Rotation;
use theo_ink::overlay::{InkOverlay, Panel, Turn};

/// `Theme.ecume` (#e8f8f0) in RGB565, as `InkBox` strokes its path.
const INK: u16 = 0xEFDE;
/// Half of `InkBox`'s 6 px stroke.
const RADIUS: f32 = 3.0;

/// An overlay painting as `InkBox` strokes.
pub fn new() -> InkOverlay {
    InkOverlay::new(INK, RADIUS)
}

/// The panel of `size` (physical pixels) with the UI turned by `rotation`.
pub fn panel(size: (u16, u16), rotation: Rotation) -> Panel {
    let turn = match rotation {
        Rotation::Deg0 => Turn::None,
        Rotation::Deg90 => Turn::Right,
        Rotation::Deg180 => Turn::Half,
        Rotation::Deg270 => Turn::Left,
    };
    Panel {
        width: size.0,
        height: size.1,
        turn,
    }
}
