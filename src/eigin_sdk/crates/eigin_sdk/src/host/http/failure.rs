/// Portable HTTP failure categories. Retain the original diagnostics for presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TransportFailureKind {
    TimedOut,
    ConnectionLost,
    Offline,
    CannotConnect,
    BadResponse,
    Other,
}

impl TransportFailureKind {
    pub(crate) fn from_ns_url_error(domain: Option<&str>, code: Option<i64>) -> Self {
        if domain != Some("NSURLErrorDomain") {
            return Self::Other;
        }

        match code {
            Some(-1001) => Self::TimedOut,
            Some(-1005) => Self::ConnectionLost,
            Some(-1009 | -1003 | -1020 | -1018) => Self::Offline,
            Some(-1004) => Self::CannotConnect,
            Some(-1011) => Self::BadResponse,
            _ => Self::Other,
        }
    }
}
