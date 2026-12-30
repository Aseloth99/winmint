//! What does not go into an image. A rule is a path in the image (`\Windows\Temp`): with it goes everything below.
//! `\Windows\Temp\*` empties the folder and keeps it, and every part may have a star (`thumbcache_*.db`).
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Exclude {
    whole: HashSet<String>,
    /// By folder: the patterns for the names in it.
    inside: HashMap<String, Vec<String>>,
    /// Those with a star further up: the folder before the first one, and the names from there on.
    deep: Vec<(String, Vec<String>)>,
}

fn plain(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// `*` stands for anything, nothing too.
fn fits(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, rest)) => name.strip_prefix(start).is_some_and(|n| match rest {
            "" => true,
            _ => n.char_indices().map(|c| c.0).chain([n.len()]).any(|i| fits(rest, &n[i..])),
        }),
    }
}

impl Exclude {
    pub fn new<S: AsRef<str>>(rules: impl IntoIterator<Item = S>) -> Exclude {
        let mut x = Exclude::default();
        for r in rules {
            let r = plain(r.as_ref());
            let star = r.find('*').map(|at| r[..at].rfind('\\').unwrap_or(0));
            if let Some(at) = star
                && r[at + 1..].contains('\\')
            {
                x.deep.push((r[..at].into(), r[at + 1..].split('\\').map(str::to_string).collect()));
                continue;
            }
            match r.rsplit_once('\\') {
                Some((dir, name)) if name.contains('*') => x.inside.entry(dir.into()).or_default().push(name.into()),
                Some(_) => {
                    x.whole.insert(r);
                }
                None => {}
            }
        }
        x
    }

    /// These paths too (names as they are: a star is a star).
    pub fn and(mut self, paths: impl IntoIterator<Item = String>) -> Exclude {
        self.whole.extend(paths.into_iter().map(|p| plain(&p)));
        self
    }

    /// `path`: as in the image, `\Users\Ada\AppData\Local\Temp\x.tmp`.
    pub fn has(&self, path: &str) -> bool {
        let p = plain(path);
        let mut rest = p.as_str();
        // the path itself, then every folder above it
        while let Some((dir, name)) = rest.rsplit_once('\\') {
            if self.whole.contains(rest) || self.inside.get(dir).is_some_and(|l| l.iter().any(|i| fits(i, name))) {
                return true;
            }
            rest = dir;
        }
        self.deep.iter().any(|(dir, names)| {
            let Some(below) = p.strip_prefix(dir.as_str()).and_then(|b| b.strip_prefix('\\')) else { return false };
            let mut at = below.split('\\');
            names.iter().all(|n| at.next().is_some_and(|a| fits(n, a)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_goes_with_everything_in_it() {
        let x = Exclude::new([r"\Windows.old", r"\Users\Ömer Ş\.claude", r"\pagefile.sys"]);
        for yes in [r"\Windows.old", r"\WINDOWS.OLD\a\b.txt", r"\Users\ömer ş\.claude\x", r"\pagefile.sys"] {
            assert!(x.has(yes), "{yes}");
        }
        for no in [r"\Windows", r"\Windows.older", r"\Users\Ömer Ş\.claude.json", r"\a\pagefile.sys", r"\", ""] {
            assert!(!x.has(no), "{no}");
        }
    }

    #[test]
    fn a_star_empties_a_folder_and_keeps_it() {
        let x = Exclude::new([r"\Windows\Temp\*", r"\Users\a\Explorer\thumbcache_*.db", r"\P\Claude_*"]);
        assert!(!x.has(r"\Windows\Temp") && x.has(r"\Windows\Temp\a") && x.has(r"\Windows\Temp\a\b"));
        assert!(x.has(r"\Users\a\Explorer\ThumbCache_256.db") && !x.has(r"\Users\a\Explorer\other.db") && !x.has(r"\Users\a\Explorer"));
        assert!(x.has(r"\P\Claude_pzs8sxrjxfjjc\LocalState\x"));
    }

    #[test]
    fn stars_match_anything() {
        assert!(fits("*", "") && fits("a*c", "abbc") && fits("a*b*c", "axxbyyc") && fits("*.log", "x.log"));
        assert!(!fits("a*c", "abd") && !fits("*.log", "x.logs") && fits("*ş*", "xşy"));
    }
}
