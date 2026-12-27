pub mod desk;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
