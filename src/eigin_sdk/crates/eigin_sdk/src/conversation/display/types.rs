/// One display block with a message-relative identity and renderer input.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ConversationContentBlock {
    pub id: String,
    pub kind: ConversationBlockKind,
    pub text: String,
    pub language: Option<String>,
}

/// Display treatment and metadata for a block of assistant text.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ConversationBlockKind {
    Paragraph,
    Code,
    Table,
    Math,
    List,
    Divider,
    Heading {
        level: ConversationHeadingLevel,
    },
    Image {
        src: String,
        alt: Option<String>,
        href: Option<String>,
    },
    Eigin {
        source: ConversationAttributionSource,
    },
}

/// ATX heading depth, from the document title to the deepest subheading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
#[repr(u8)]
pub enum ConversationHeadingLevel {
    H1 = 1,
    H2 = 2,
    H3 = 3,
    H4 = 4,
    H5 = 5,
    H6 = 6,
}

impl ConversationHeadingLevel {
    pub(super) fn from_depth(depth: usize) -> Option<Self> {
        match depth {
            1 => Some(Self::H1),
            2 => Some(Self::H2),
            3 => Some(Self::H3),
            4 => Some(Self::H4),
            5 => Some(Self::H5),
            6 => Some(Self::H6),
            _ => None,
        }
    }
}

/// Provider whose attribution the host should display.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ConversationAttributionSource {
    AppleWeather,
}

/// A complete attribution fence in the original lines (LF, CRLF or CR), including delimiters.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ConversationAttributionMarker {
    pub source: ConversationAttributionSource,
    /// Zero-based index of the opening fence.
    pub start_line: u64,
    /// Exclusive end, immediately after the closing fence.
    pub end_line: u64,
}
