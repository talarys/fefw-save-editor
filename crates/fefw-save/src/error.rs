#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("not a Fortune's Weave save file")]
    NotASave,
    #[error("checksum mismatch in {what}")]
    Checksum { what: &'static str },
    #[error("corrupt save: {0}")]
    Corrupt(String),
    #[error("rejected: {0}")]
    Rejected(String),
    /// A save of several slots stopped part way; the slots in `written` are already on disk.
    #[error("save stopped after writing [{}]: {source}", written.join(", "))]
    Partial {
        written: Vec<String>,
        source: Box<SaveError>,
    },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, SaveError>;
