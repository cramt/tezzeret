//! Which row of a long list is picked, and which ones fit on screen. Amane's
//! own scroll area can't be told to follow the picked row.

use amane::Key;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct List {
    picked: usize,
    first: usize,
}

impl List {
    /// The rows to draw: `room` of `len`, always with the picked one.
    pub fn visible(self, len: usize, room: usize) -> std::ops::Range<usize> {
        let picked = self.picked(len);
        let first = self.first.min(len.saturating_sub(room));
        let first = first.clamp((picked + 1).saturating_sub(room), picked);
        first..(first + room).min(len)
    }

    pub fn picked(self, len: usize) -> usize {
        self.picked.min(len.saturating_sub(1))
    }

    /// Moves by keys or the wheel, one step or many.
    pub fn go(&mut self, by: isize, len: usize, room: usize) {
        self.first = self.visible(len, room).start;
        let last = len.saturating_sub(1);
        self.picked = self.picked(len).saturating_add_signed(by).min(last);
        self.first = self.visible(len, room).start;
    }

    /// How many rows a key moves in a list with this many columns.
    pub fn step(key: Key, columns: isize) -> Option<isize> {
        match key {
            Key::Up => Some(-columns),
            Key::Down => Some(columns),
            Key::Tab => Some(1),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_picked_row() {
        let mut list = List::default();
        assert_eq!(list.visible(10, 4), 0..4);
        for _ in 0..4 {
            list.go(1, 10, 4);
        }
        assert_eq!((list.picked(10), list.visible(10, 4)), (4, 1..5));
        // Going back up only scrolls once it has to.
        list.go(-2, 10, 4);
        assert_eq!((list.picked(10), list.visible(10, 4)), (2, 1..5));
        list.go(-9, 10, 4);
        assert_eq!((list.picked(10), list.visible(10, 4)), (0, 0..4));
        list.go(99, 10, 4);
        assert_eq!((list.picked(10), list.visible(10, 4)), (9, 6..10));
    }

    #[test]
    fn survives_a_shrinking_list() {
        let mut list = List::default();
        list.go(9, 10, 4);
        assert_eq!((list.picked(2), list.visible(2, 4)), (1, 0..2));
        assert_eq!((list.picked(0), list.visible(0, 4)), (0, 0..0));
    }
}
