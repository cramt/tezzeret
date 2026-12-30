//! `msg media ...`, the media keys, each with a line in the journal.
//!
//! A key that "does nothing" can fail in two places we can't tell apart from
//! the outside: the player that got it ignored it, or the sound came from
//! something that isn't that player (another tab of the same browser, an app
//! with no MPRIS at all). So each line has the players before and after, which
//! one got the key, and every stream the sound server is playing.

use std::{
    cell::RefCell,
    fmt::{self, Display},
    rc::Rc,
    thread,
    time::Duration,
};

use amane::{Media, Service};
use libpulse_binding::{
    callbacks::ListResult,
    context::{Context, FlagSet, State},
    mainloop::standard::{IterateResult, Mainloop},
    operation,
    proplist::properties,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Next,
    Previous,
}

impl Command {
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "toggle" => Some(Self::Toggle),
            "next" => Some(Self::Next),
            "previous" => Some(Self::Previous),
            _ => None,
        }
    }
}

impl Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Toggle => "toggle",
            Self::Next => "next",
            Self::Previous => "previous",
        })
    }
}

/// Amane polls the players once a second, so by then they've answered.
const SETTLE: Duration = Duration::from_millis(1500);

pub fn send(command: Command) {
    let before = players();
    match command {
        Command::Toggle => Media::play_pause(),
        Command::Next => Media::next(),
        Command::Previous => Media::previous(),
    }
    thread::spawn(move || {
        thread::sleep(SETTLE);
        let after = players();
        let streams = streams();
        eprintln!("{}", line(command, &before, &after, streams.as_deref()));
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Player {
    name: String,
    identity: String,
    title: String,
    playing: bool,
    /// The one Amane sends the key to.
    active: bool,
}

impl Display for Player {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mark = if self.active { "*" } else { "" };
        let state = if self.playing { "playing" } else { "paused" };
        write!(
            f,
            "{mark}{} {state} {:?} ({})",
            self.identity, self.title, self.name
        )
    }
}

fn players() -> Vec<Player> {
    let media = Media::read();
    let active = media.active().map(|player| player.name().to_owned());
    media
        .players()
        .iter()
        .map(|player| Player {
            name: player.name().into(),
            identity: player.identity().into(),
            title: player.title().into(),
            playing: player.playing(),
            active: active.as_deref() == Some(player.name()),
        })
        .collect()
}

/// A playback stream on the sound server: what's actually making noise.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stream {
    application: String,
    media: String,
    /// Paused by the app itself.
    corked: bool,
    muted: bool,
}

impl Display for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = match (self.corked, self.muted) {
            (true, _) => "corked",
            (false, true) => "muted",
            (false, false) => "running",
        };
        write!(f, "{} {state} {:?}", self.application, self.media)
    }
}

/// None when the sound server can't be asked.
fn streams() -> Option<Vec<Stream>> {
    let mut mainloop = Mainloop::new()?;
    let mut context = Context::new(&mainloop, "tezzeret-shell media log")?;
    context.connect(None, FlagSet::NOFLAGS, None).ok()?;
    let iterate =
        |mainloop: &mut Mainloop| matches!(mainloop.iterate(true), IterateResult::Success(_));
    loop {
        if !iterate(&mut mainloop) {
            return None;
        }
        match context.get_state() {
            State::Ready => break,
            State::Failed | State::Terminated => return None,
            _ => {}
        }
    }
    let found = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&found);
    let listing = context
        .introspect()
        .get_sink_input_info_list(move |result| {
            if let ListResult::Item(input) = result {
                let property = |key| input.proplist.get_str(key).unwrap_or_default();
                sink.borrow_mut().push(Stream {
                    application: property(properties::APPLICATION_NAME),
                    media: property(properties::MEDIA_NAME),
                    corked: input.corked,
                    muted: input.mute,
                });
            }
        });
    while listing.get_state() == operation::State::Running {
        if !iterate(&mut mainloop) {
            return None;
        }
    }
    context.disconnect();
    Some(found.take())
}

fn line(
    command: Command,
    before: &[Player],
    after: &[Player],
    streams: Option<&[Stream]>,
) -> String {
    fn list<T: Display>(items: &[T]) -> String {
        if items.is_empty() {
            return "none".into();
        }
        items
            .iter()
            .map(T::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
    let streams = streams.map_or_else(|| "unknown, no sound server".into(), list);
    format!(
        "media key {command}: players before: {}; after: {}; sound streams: {streams}",
        list(before),
        list(after),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zen(playing: bool) -> Player {
        Player {
            name: "org.mpris.MediaPlayer2.firefox.instance_1_102".into(),
            identity: "Mozilla zen".into(),
            title: "Some video".into(),
            playing,
            active: true,
        }
    }

    #[test]
    fn parses_what_main_documents() {
        assert_eq!(Command::parse("toggle"), Some(Command::Toggle));
        assert_eq!(Command::parse("next"), Some(Command::Next));
        assert_eq!(Command::parse("previous"), Some(Command::Previous));
        assert_eq!(Command::parse("pause"), None);
    }

    #[test]
    fn line_shows_the_target_its_change_and_what_still_plays() {
        let discord = Stream {
            application: "Discord".into(),
            media: "playback".into(),
            corked: false,
            muted: false,
        };
        let zen_stream = Stream {
            application: "Zen".into(),
            media: "AudioStream".into(),
            corked: true,
            muted: false,
        };
        assert_eq!(
            line(
                Command::Toggle,
                &[zen(true)],
                &[zen(false)],
                Some(&[zen_stream, discord])
            ),
            "media key toggle: \
             players before: *Mozilla zen playing \"Some video\" (org.mpris.MediaPlayer2.firefox.instance_1_102); \
             after: *Mozilla zen paused \"Some video\" (org.mpris.MediaPlayer2.firefox.instance_1_102); \
             sound streams: Zen corked \"AudioStream\", Discord running \"playback\""
        );
    }

    #[test]
    fn line_says_when_nothing_is_there() {
        assert_eq!(
            line(Command::Next, &[], &[], None),
            "media key next: players before: none; after: none; \
             sound streams: unknown, no sound server"
        );
    }
}
