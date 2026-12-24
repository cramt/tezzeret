#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Children run left to right.
    Row,
    /// Children run top to bottom.
    Column,
}

impl Axis {
    pub fn flipped(self) -> Self {
        match self {
            Axis::Row => Axis::Column,
            Axis::Column => Axis::Row,
        }
    }

    /// COSMIC's "split along the longer side". Strict, so a square is a column.
    pub(crate) fn along_longer((w, h): (i32, i32)) -> Self {
        if w > h { Axis::Row } else { Axis::Column }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub const ALL: [Self; 4] = [Self::Left, Self::Up, Self::Right, Self::Down];

    pub fn axis(self) -> Axis {
        match self {
            Direction::Left | Direction::Right => Axis::Row,
            Direction::Up | Direction::Down => Axis::Column,
        }
    }

    /// Towards higher child indices.
    pub fn is_forward(self) -> bool {
        matches!(self, Direction::Right | Direction::Down)
    }

    pub fn opposite(self) -> Self {
        match self {
            Direction::Left => Direction::Right,
            Direction::Right => Direction::Left,
            Direction::Up => Direction::Down,
            Direction::Down => Direction::Up,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn size(self) -> (i32, i32) {
        (self.w, self.h)
    }

    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    pub fn length(self, axis: Axis) -> i32 {
        match axis {
            Axis::Row => self.w,
            Axis::Column => self.h,
        }
    }

    /// Takes `n` px off each side, never going below a 1 px rect.
    pub fn inset(self, n: i32) -> Self {
        self.trim(Sides::all(n))
    }

    pub fn trim(self, s: Sides) -> Self {
        Self {
            x: self.x + s.left,
            y: self.y + s.up,
            w: (self.w - s.left - s.right).max(1),
            h: (self.h - s.up - s.down).max(1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sides {
    pub left: i32,
    pub right: i32,
    pub up: i32,
    pub down: i32,
}

impl Sides {
    pub const fn all(n: i32) -> Self {
        Self {
            left: n,
            right: n,
            up: n,
            down: n,
        }
    }

    pub(crate) fn set(&mut self, dir: Direction, n: i32) {
        match dir {
            Direction::Left => self.left = n,
            Direction::Right => self.right = n,
            Direction::Up => self.up = n,
            Direction::Down => self.down = n,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gaps {
    /// Around the whole layout.
    pub outer: i32,
    /// Between neighbouring windows, and once more along the layout's edge
    /// (COSMIC does that too: with `(0, 8)` a lone window sits 8 px in).
    pub inner: i32,
}

/// Everything about the output a layout decision can depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// The work area: the output minus panels.
    pub area: Rect,
    /// The whole output, which is what decides how a root gets split.
    pub output: (i32, i32),
    pub gaps: Gaps,
}
