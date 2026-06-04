use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoyoteError {
    #[error("serenity error: {0}")]
    Serenity(#[from] serenity::Error),

    #[error("database error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
}

pub type Result<T> = std::result::Result<T, CoyoteError>;
