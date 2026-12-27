pub mod app;
pub mod code;
pub mod desk;
pub mod gallery;
pub mod look;
pub mod needs;
pub mod read;
pub mod shelf;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
