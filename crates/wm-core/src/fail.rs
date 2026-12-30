//! What can go wrong: a key of the dictionary (`words.rs` has the sentences), Windows' own code, and one more word where
//! it helps (a file, a disk, what a tool said).

pub type Res<T> = Result<T, Fail>;

#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// The user stopped it.
    Stopped,
    Known { key: &'static str, code: Option<u32>, about: String },
}

impl Fail {
    pub fn key(key: &'static str) -> Fail {
        Fail::Known { key, code: None, about: String::new() }
    }

    pub fn code(key: &'static str, code: u32) -> Fail {
        Fail::Known { key, code: Some(code), about: String::new() }
    }

    pub fn about(key: &'static str, about: impl std::fmt::Display) -> Fail {
        Fail::Known { key, code: None, about: about.to_string() }
    }

    /// The same failure, with the file or the disk it is about.
    pub fn with(self, what: impl std::fmt::Display) -> Fail {
        match self {
            Fail::Known { key, code, about } if about.is_empty() => Fail::Known { key, code, about: what.to_string() },
            other => other,
        }
    }

    pub fn is(&self, name: &str) -> bool {
        matches!(self, Fail::Known { key, .. } if *key == name)
    }
}

/// A Windows call's error under a key of ours.
pub fn os(key: &'static str) -> impl Fn(windows::core::Error) -> Fail {
    move |e| Fail::code(key, win32(e.code().0 as u32))
}

pub fn io(key: &'static str) -> impl Fn(std::io::Error) -> Fail {
    move |e| match e.raw_os_error() {
        Some(c) => Fail::code(key, c as u32),
        None => Fail::about(key, e),
    }
}

/// 0x8007xxxx carries a plain Windows error number.
pub fn win32(code: u32) -> u32 {
    if code & 0xFFFF_0000 == 0x8007_0000 { code & 0xFFFF } else { code }
}
