use crate::types::DbError;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("configuration error: {0}")]
    Config(String),

    #[error(transparent)]
    Http(#[from] reqwest::Error),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error("database error: {0}")]
    Db(Box<DbError>),

    #[error("server error (HTTP {status}): {body}")]
    Server { status: u16, body: String },
}

impl Error {
    pub fn sqlstate(&self) -> Option<&str> {
        match self {
            Error::Db(e) => e.code.as_deref(),
            _ => None,
        }
    }
}

impl From<DbError> for Error {
    fn from(value: DbError) -> Self {
        Self::Db(Box::new(value))
    }
}
