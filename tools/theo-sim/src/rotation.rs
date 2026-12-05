//! Portrait/landscape state of the simulated panel.

/// Panel orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// 368 x 448.
    Portrait,
    /// 448 x 368.
    Landscape,
}

impl Orientation {
    /// Returns the window size in physical pixels.
    #[must_use]
    pub fn size(self) -> (u32, u32) {
        match self {
            Orientation::Portrait => (368, 448),
            Orientation::Landscape => (448, 368),
        }
    }

    fn flipped(self) -> Self {
        match self {
            Orientation::Portrait => Orientation::Landscape,
            Orientation::Landscape => Orientation::Portrait,
        }
    }
}

/// Orientation that never changes while the pointer is down.
#[derive(Debug)]
pub struct Rotation {
    orientation: Orientation,
    pointer_down: bool,
    pending: bool,
}

impl Default for Rotation {
    fn default() -> Self {
        Self::new()
    }
}

impl Rotation {
    /// Starts in portrait.
    #[must_use]
    pub fn new() -> Self {
        Self {
            orientation: Orientation::Portrait,
            pointer_down: false,
            pending: false,
        }
    }

    /// Returns the current orientation.
    #[must_use]
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// Asks for a flip; returns the new orientation, or `None` if deferred.
    pub fn request(&mut self) -> Option<Orientation> {
        if self.pointer_down {
            self.pending = true;
            return None;
        }
        self.orientation = self.orientation.flipped();
        Some(self.orientation)
    }

    /// Records the pointer state; applies a pending flip on release.
    pub fn pointer(&mut self, down: bool) -> Option<Orientation> {
        self.pointer_down = down;
        if down || !self.pending {
            return None;
        }
        self.pending = false;
        self.request()
    }
}

#[cfg(test)]
#[path = "rotation_tests.rs"]
mod rotation_tests;
