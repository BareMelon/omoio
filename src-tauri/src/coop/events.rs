use super::Trouble;
/// How the picture is doing, for both players to be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// It is sent.
    Sent,
    /// It is sent at 30 pictures a second, since no graphics card encodes it.
    Slow,
    /// The window is minimised, so there is nothing new to see.
    Hidden,
    /// It has ended for good.
    Ended(Trouble),
}

use std::time::{Duration, Instant};
/// What the friend's page says.
pub enum Said {
    Connected,
    /// A pad packet as it came. Whether it is a good one is for `FriendPad`.
    Pad(Vec<u8>),
    Ctl(String),
    /// How the picture is doing on this PC.
    View(View),
    /// The connection has ended, and why, for the log. A new one may be made,
    /// as often as `Tries` says. A page that closes a channel or says too long
    /// a text ends up here too. One that does so after more than ten seconds
    /// each time is connected again each time, which costs a handshake.
    Closed(&'static str),
    /// It was ended because the friend's side sent far too much or opened a
    /// channel of its own. The session ends with it: a new one would only go
    /// the same way.
    CutOff(&'static str),
}

/// How often in a row a connection is made that doesn't last.
pub(super) const TRIES: u32 = 3;
const LASTED: Duration = Duration::from_secs(10);

/// Counts the connections of a session, so that one that breaks off again and
/// again isn't made for ever.
#[derive(Default)]
pub struct Tries {
    made: u32,
    connected: Option<Instant>,
}

impl Tries {
    pub fn connected(&mut self, now: Instant) {
        self.connected = Some(now);
    }

    /// Whether another may be made after the last one. The count starts over
    /// after one that lasted a while, not one that only came to be.
    pub fn another(&mut self, now: Instant) -> bool {
        if self
            .connected
            .take()
            .is_some_and(|since| now.duration_since(since) >= LASTED)
        {
            self.made = 0;
        }
        self.made += 1;
        self.made <= TRIES
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// The PC slept, and the pad waits for its slot to be free again.
    NotBack,
    /// The driver takes nothing for it any more.
    Gone,
}
