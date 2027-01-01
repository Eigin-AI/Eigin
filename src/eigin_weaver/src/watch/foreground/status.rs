#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub(crate) enum Status {
    Review = b'R',
    Human = b'H',
    Solo = b'S',
    SoloWorking = b'W',
    SoloBlocked = b'B',
    SoloHuman = b'D',
    SoloUnsafe = b'X',
    SoloMinute = b'M',
    SoloTrack = b'T',
    SoloUnavailable = b'U',
    Confirm = b'C',
    Rearmed = b'A',
    Off = b'o',
    Stale = b's',
    Checking = b'c',
    Bindings = b'p',
    Changed = b'd',
    UnconfirmedTrack = b'F',
    Track = b't',
    Unavailable = b'u',
    Working = b'w',
    Worker = b'r',
    Blocked = b'b',
    Unsafe = b'x',
    Idle = b'i',
    Minute = b'm',
}

impl Status {
    pub(super) fn with_solo(self, solo: bool) -> Self {
        if !solo {
            return self;
        }
        match self {
            Self::Track => Self::SoloTrack,
            Self::Unavailable => Self::SoloUnavailable,
            Self::Idle => Self::Solo,
            Self::Minute => Self::SoloMinute,
            Self::Working => Self::SoloWorking,
            Self::Blocked => Self::SoloBlocked,
            Self::Human => Self::SoloHuman,
            Self::Unsafe => Self::SoloUnsafe,
            other => other,
        }
    }

    /// Keep unknown reasons out of legacy status frames.
    pub(crate) fn legacy(self) -> Self {
        match self {
            Self::UnconfirmedTrack | Self::SoloTrack => Self::Track,
            Self::SoloUnavailable => Self::Unavailable,
            Self::SoloWorking => Self::Working,
            Self::SoloBlocked | Self::SoloHuman => Self::Blocked,
            Self::SoloUnsafe => Self::Unsafe,
            Self::Solo => Self::Idle,
            Self::SoloMinute => Self::Minute,
            Self::Human | Self::Review => Self::Blocked,
            Self::Confirm | Self::Rearmed => Self::Bindings,
            other => other,
        }
    }

    /// Decode only known, content-free status bytes.
    pub(crate) fn decode(byte: u8) -> Option<Self> {
        [
            Self::Review,
            Self::Human,
            Self::Solo,
            Self::SoloWorking,
            Self::SoloBlocked,
            Self::SoloHuman,
            Self::SoloUnsafe,
            Self::SoloMinute,
            Self::SoloTrack,
            Self::SoloUnavailable,
            Self::Confirm,
            Self::Rearmed,
            Self::Off,
            Self::Stale,
            Self::Checking,
            Self::Bindings,
            Self::Changed,
            Self::Track,
            Self::UnconfirmedTrack,
            Self::Unavailable,
            Self::Working,
            Self::Worker,
            Self::Blocked,
            Self::Unsafe,
            Self::Idle,
            Self::Minute,
        ]
        .into_iter()
        .find(|s| *s as u8 == byte)
    }

    /// Fit the reason beside “Read-only” in a 32-column terminal.
    pub(crate) fn compact(self) -> &'static str {
        match self {
            Self::Stale => "owner silent",
            Self::SoloWorking => "solo Ops working",
            Self::SoloBlocked => "solo blocked",
            Self::SoloHuman => "solo human blocker",
            Self::SoloUnsafe => "solo unsafe",
            Self::Working => "workers Ops working",
            Self::Blocked => "workers blocked",
            Self::Unsafe => "workers unsafe",
            Self::Review => "worker review due",
            Self::Human => "workers human block",
            Self::Confirm => "confirm coverage",
            Self::Solo => "solo idle <60s",
            Self::SoloMinute => "solo idle 60s+",
            Self::Rearmed => "worker rearmed",
            Self::Idle => "workers idle <60s",
            Self::Minute => "workers idle 60s+",
            Self::Bindings => "check bindings/pins",
            Self::Changed => "confirm new pins",
            Self::UnconfirmedTrack => "check track state",
            Self::Track => "workers check track",
            Self::SoloTrack => "solo check track",
            Self::Unavailable => "workers Herdr/pins",
            Self::SoloUnavailable => "solo Herdr/pins",
            _ => self.label(),
        }
    }

    /// Shared wording for headless and interactive views.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::SoloWorking => "solo · Orchestrator working",
            Self::SoloBlocked => "solo · blocked",
            Self::SoloHuman => "solo · human blocker unresolved",
            Self::SoloUnsafe => "solo · unsafe",
            Self::Review => "worker finished · review pending",
            Self::Human => "human blocker unresolved · workers",
            Self::Confirm => "confirm coverage",
            Self::Solo => "solo · idle under 60s",
            Self::SoloMinute => "solo · idle verified 60s+",
            Self::Rearmed => "worker rearmed",
            Self::Off => "off",
            Self::Stale => "unavailable: owner silent",
            Self::Checking => "checking",
            Self::Bindings => "unavailable: check bindings and roster; confirm coverage",
            Self::Changed => "unavailable: bindings changed; restart or confirm coverage",
            Self::UnconfirmedTrack => "unconfirmed · check track state",
            Self::Track => "unavailable: check track state · workers",
            Self::SoloTrack => "solo · unavailable: check track state",
            Self::Unavailable => "unavailable: check Herdr and pins · workers",
            Self::SoloUnavailable => "solo · unavailable: check Herdr and pins",
            Self::Working => "Orchestrator working · workers",
            Self::Worker => "worker working",
            Self::Blocked => "blocked · workers",
            Self::Unsafe => "unsafe · workers",
            Self::Idle => "idle under 60s · workers",
            Self::Minute => "idle verified 60s+ · workers",
        }
    }
}
