use std::fmt;
use std::path::PathBuf;

use crate::{RotationError, TagId};

#[derive(Debug)]
pub enum UndoError {
    FileNotFound(PathBuf),
    TagNotFound(TagId),
    /// The folder's tag file could not be written (read-only, held by another program, or with a
    /// mistake from a hand edit), so a step on the tag list did not happen.
    TagsNotSaved(String),
    Io(std::io::Error),
    /// A rename step would put a file on a name another file (or its comment, subtitle or
    /// transcript) already has; nothing was changed.
    NameTaken(PathBuf),
    /// A rename step would make the name of a sidecar (a screenshot, a subtitle file or the
    /// transcript) longer than a folder takes, so it could not follow; nothing was changed
    /// (#526).
    NameTooLong(PathBuf),
    /// A video could not be turned (back).
    Rotation(PathBuf, RotationError),
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UndoError::FileNotFound(p) => write!(f, "File not found: {}", p.display()),
            UndoError::TagNotFound(id) => write!(f, "Tag not found: {:?}", id),
            UndoError::TagsNotSaved(e) => write!(f, "Tags not saved: {}", e),
            UndoError::Io(e) => write!(f, "I/O: {}", e),
            UndoError::NameTaken(p) => write!(f, "Name already taken: {}", p.display()),
            UndoError::NameTooLong(p) => write!(f, "Name too long: {}", p.display()),
            UndoError::Rotation(p, e) => write!(f, "{} not turned: {}", p.display(), e),
        }
    }
}

impl UndoError {
    /// Why a step on the tag `id` failed: the list has no such tag (or one it cannot star), else
    /// the tag file refused the write.
    pub(crate) fn tag_step(id: TagId, error: Box<dyn std::error::Error + Send + Sync>) -> Self {
        use std::io::ErrorKind::{InvalidInput, NotFound};
        match error.downcast_ref::<std::io::Error>() {
            Some(e) if matches!(e.kind(), NotFound | InvalidInput) => UndoError::TagNotFound(id),
            _ => UndoError::TagsNotSaved(error.to_string()),
        }
    }
}

impl std::error::Error for UndoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            UndoError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for UndoError {
    fn from(e: std::io::Error) -> Self {
        UndoError::Io(e)
    }
}
