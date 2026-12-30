//! The two languages. The app and the restore program say once which one; everything the core has to say goes through
//! `t` and `tf!`.
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(yes: bool) {
    ENGLISH.store(yes, Ordering::Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn t(tr: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { tr }
}

/// `tf!("{} dosya", "{} files", n)`
#[macro_export]
macro_rules! tf {
    ($tr:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lang::english() { format!($en $(, $a)*) } else { format!($tr $(, $a)*) }
    };
}

/// 151204 → "151.204" / "151,204"
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let point = t(".", ",");
    digits.char_indices().fold(String::new(), |s, (i, c)| if i > 0 && (digits.len() - i) % 3 == 0 { s + point + &c.to_string() } else { s + &c.to_string() })
}

/// A size as people read it: "21,4 GB" (tr), "21.4 GB" (en).
pub fn bytes(n: u64) -> String {
    let n = n as f64;
    let (v, unit, one) = match n {
        n if n >= (1u64 << 40) as f64 => (n / (1u64 << 40) as f64, "TB", true),
        n if n >= (1u64 << 30) as f64 => (n / (1u64 << 30) as f64, "GB", true),
        n if n >= (1u64 << 20) as f64 => (n / (1u64 << 20) as f64, "MB", false),
        n => (n / 1024.0, "KB", false),
    };
    let s = if one { format!("{v:.1}") } else { format!("{v:.0}") };
    let s = s.strip_suffix(".0").map(str::to_string).unwrap_or(s);
    format!("{} {unit}", if english() { s } else { s.replace('.', ",") })
}

#[cfg(test)]
mod tests {
    use super::{bytes, count};

    #[test]
    fn sizes_read_well() {
        assert_eq!(bytes(0), "0 KB");
        assert_eq!(bytes(700 << 20), "700 MB");
        assert_eq!(bytes(22_968_129_536), "21,4 GB");
        assert_eq!(bytes(2 << 30), "2 GB");
        assert_eq!(bytes(3 << 40), "3 TB");
    }

    #[test]
    fn numbers_read_well() {
        for (n, s) in [(0, "0"), (999, "999"), (1000, "1.000"), (43_210, "43.210"), (151_204, "151.204"), (1_000_000, "1.000.000")] {
            assert_eq!(count(n), s);
        }
    }
}
