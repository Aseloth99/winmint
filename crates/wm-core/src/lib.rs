//! WinMint's work, without a window: Windows images (`wim`), install media (`iso`), and the jobs made of them.
pub mod backup;
pub mod care;
pub mod check;
pub mod clean;
pub mod deploy;
pub mod disks;
pub mod exclude;
pub mod fail;
pub mod hive;
pub mod iso;
pub mod job;
pub mod lang;
pub mod machine;
pub mod peek;
pub mod points;
pub mod safe;
pub mod shadow;
pub mod start;
pub mod tools;
pub mod traces;
pub mod undo;
pub mod usb;
pub mod wim;
pub mod winre;
mod words;

pub use fail::{Fail, Res};
pub mod wire;
