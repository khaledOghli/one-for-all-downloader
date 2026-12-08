//! One for All download engine: everything the desktop app, the web server
//! and the command line have in common.

pub mod catch;
pub mod convert;
pub mod create;
pub mod direct;
pub mod error;
pub mod folders;
pub mod gallery;
pub mod items;
pub mod latest;
pub mod model;
pub mod net;
pub mod paths;
pub mod process;
pub mod safety;
pub mod service;
pub mod sniff;
pub mod squeeze;
pub mod store;
pub mod tools;
pub mod watched;
pub mod ytdlp;

pub use error::{Error, ErrorCode, Result};
pub use service::{Hosted, Service};
