//! Super on its own: pressed and let go with nothing else in between, the
//! way COSMIC opens its launcher.

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SuperTap {
    #[default]
    Up,
    /// Down, and nothing else has happened yet.
    Clean,
    /// Down, but it was part of something else.
    Spoiled,
}

impl SuperTap {
    /// Whether this was the end of a tap.
    pub fn super_changed(&mut self, down: bool) -> bool {
        let was = std::mem::take(self);
        if down {
            *self = match was {
                Self::Up => Self::Clean,
                held => held,
            };
            false
        } else {
            was == Self::Clean
        }
    }

    /// Another key, a click, another modifier: Super was a modifier after all.
    pub fn spoil(&mut self) {
        if *self == Self::Clean {
            *self = Self::Spoiled;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn down_and_up_is_a_tap() {
        let mut t = SuperTap::default();
        assert!(!t.super_changed(true));
        assert!(t.super_changed(false));
        assert_eq!(t, SuperTap::Up);
    }

    #[test]
    fn anything_in_between_is_not() {
        let mut t = SuperTap::default();
        t.super_changed(true);
        t.spoil();
        assert!(!t.super_changed(false));
        // And the next one is a tap again.
        t.super_changed(true);
        assert!(t.super_changed(false));
    }

    #[test]
    fn spoiling_while_up_does_nothing() {
        let mut t = SuperTap::default();
        t.spoil();
        t.super_changed(true);
        assert!(t.super_changed(false));
    }

    #[test]
    fn a_second_super_down_keeps_what_the_first_saw() {
        let mut t = SuperTap::default();
        t.super_changed(true);
        t.spoil();
        t.super_changed(true);
        assert!(!t.super_changed(false));
    }
}
