//! What is in an image file, for people: every backup in it is a point in time. The facts stand in the file's own XML,
//! under a name of ours, so that a file found years later still says what it is.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fail::{Fail, Res};
use crate::iso;
use crate::start::IMAGE_ON_DISC;
use crate::wim::{Image, Wim};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub index: u32,
    pub name: String,
    /// "2026-12-30T11:05:00" (local time)
    pub date: String,
    pub computer: String,
    /// "Windows 11 Pro 25H2 (26200.7462)"
    pub windows: String,
    /// The kinds of personal things that were left out (`traces`).
    pub left_out: Vec<String>,
    /// How much it needs on a disk.
    pub bytes: u64,
    pub language: String,
    /// The number of the image with the recovery environment that belongs to it (0 = none).
    pub recovery: u32,
    /// Made by WinMint (else any Windows image: a setup disc's).
    pub ours: bool,
}

fn escape(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).map(|c| match c { '&' => "&amp;".into(), '<' => "&lt;".into(), '>' => "&gt;".into(), '"' => "&quot;".into(), c => c.to_string() }).collect()
}

fn plain(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The first `<NAME …>…</NAME>`: what is between them.
fn within<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    let open = format!("<{name}");
    loop {
        let at = from + xml[from..].find(&open)?;
        let after = &xml[at + open.len()..];
        from = at + open.len();
        if !after.starts_with(['>', ' ']) {
            continue; // <NAMES>
        }
        let body = &after[after.find('>')? + 1..];
        return Some(&body[..body.find(&format!("</{name}>"))?]);
    }
}

fn text(xml: &str, name: &str) -> String {
    within(xml, name).map(plain).unwrap_or_default().trim().to_string()
}

/// The `<IMAGE INDEX="n">…</IMAGE>` parts.
fn images(xml: &str) -> Vec<(u32, &str)> {
    let mut all = Vec::new();
    for part in xml.split("<IMAGE ").skip(1) {
        let Some((head, body)) = part.split_once('>') else { continue };
        let index = head.split("INDEX=\"").nth(1).and_then(|i| i.split('"').next()).and_then(|i| i.parse().ok());
        if let Some(i) = index {
            all.push((i, body.split("</IMAGE>").next().unwrap_or(body)));
        }
    }
    all
}

/// The backups (or the editions of a setup disc) in the file's XML.
pub fn read(xml: &str) -> Vec<Point> {
    let all = images(xml);
    all.iter()
        .filter(|(_, x)| !["recovery", "unfinished"].contains(&text(x, "WMKIND").as_str()))
        .map(|&(index, x)| {
            let ours = within(x, "WINMINT").unwrap_or("");
            let id = text(ours, "WMID");
            let left: String = text(ours, "WMLEFTOUT");
            Point {
                index,
                name: Some(text(x, "NAME")).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("#{index}")),
                date: text(ours, "WMDATE"),
                computer: text(ours, "WMCOMPUTER"),
                windows: Some(text(ours, "WMWINDOWS")).filter(|w| !w.is_empty()).unwrap_or_else(|| text(x, "DISPLAYNAME")),
                left_out: left.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
                bytes: text(x, "TOTALBYTES").parse().unwrap_or(0),
                language: within(x, "LANGUAGES").map(|l| text(l, "DEFAULT")).unwrap_or_default(),
                recovery: all.iter().find(|(_, r)| !id.is_empty() && text(r, "WMKIND") == "recovery" && text(r, "WMID") == id).map_or(0, |r| r.0),
                ours: !ours.is_empty(),
            }
        })
        .collect()
}

/// Which Windows it is, by what Windows' own capture wrote into the XML: "Windows 11 Pro (26200.7462)".
pub fn windows_of(xml: &str) -> String {
    let v = within(xml, "VERSION").unwrap_or("");
    let build: u32 = text(v, "BUILD").parse().unwrap_or(0);
    format!("{} ({build}.{})", crate::machine::windows_name(build, &text(xml, "EDITIONID")), Some(text(v, "SPBUILD")).filter(|s| !s.is_empty()).unwrap_or_else(|| "0".into()))
}

/// What is said about a new image.
pub struct Facts<'a> {
    /// The same for a backup and its recovery environment.
    pub id: &'a str,
    pub recovery: bool,
    pub name: &'a str,
    pub date: &'a str,
    pub computer: &'a str,
    pub windows: &'a str,
    pub left_out: &'a [String],
    /// Until everything is done the point is nobody's: it does not show.
    pub finished: bool,
}

/// Puts the facts into an image's XML; what Windows wrote there itself stays.
pub fn describe(xml: &str, f: &Facts) -> String {
    let mut x = xml.to_string();
    for name in ["NAME", "DESCRIPTION", "DISPLAYNAME", "DISPLAYDESCRIPTION", "WINMINT"] {
        if let Some(b) = within(&x, name) {
            let whole = format!("<{name}>{b}</{name}>");
            x = x.replacen(&whole, "", 1);
        }
    }
    let ours = format!(
        "<NAME>{n}</NAME><DESCRIPTION>{d}</DESCRIPTION><DISPLAYNAME>{n}</DISPLAYNAME><DISPLAYDESCRIPTION>{d}</DISPLAYDESCRIPTION>\
         <WINMINT><WMKIND>{k}</WMKIND><WMID>{id}</WMID><WMDATE>{date}</WMDATE><WMCOMPUTER>{c}</WMCOMPUTER><WMWINDOWS>{w}</WMWINDOWS><WMLEFTOUT>{l}</WMLEFTOUT></WINMINT>",
        n = escape(f.name),
        d = escape(&format!("{} · {}", f.windows, f.computer)),
        k = if f.recovery { "recovery" } else if f.finished { "system" } else { "unfinished" },
        id = escape(f.id),
        date = escape(f.date),
        c = escape(f.computer),
        w = escape(f.windows),
        l = escape(&f.left_out.join(",")),
    );
    match x.rfind("</IMAGE>") {
        Some(at) => {
            x.insert_str(at, &ours);
            x
        }
        None => format!("<IMAGE>{ours}</IMAGE>"),
    }
}

pub fn say(image: &Image, f: &Facts) -> Res<()> {
    image.set_xml(&describe(&image.xml()?, f))
}

/// The points of a file. Reading needs no administrator rights.
pub fn of(file: &Path) -> Res<Vec<Point>> {
    let points = read(&Wim::open(file, &std::env::temp_dir())?.xml()?);
    if points.is_empty() { Err(Fail::key("no_point").with(file.display())) } else { Ok(points) }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub path: PathBuf,
    pub size: u64,
    pub points: Vec<Point>,
    /// A disc that starts by itself, not a backup file.
    pub disc: bool,
}

/// WinMint's own backups in a folder.
pub fn in_folder(dir: &Path) -> Vec<Found> {
    let Ok(l) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut all: Vec<Found> = l
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wim")) && p.is_file())
        .filter_map(|path| {
            let points: Vec<Point> = of(&path).ok()?.into_iter().filter(|p| p.ours).collect();
            (!points.is_empty()).then(|| Found { size: path.metadata().map(|m| m.len()).unwrap_or(0), path, points, disc: false })
        })
        .collect();
    all.sort_by(|a, b| b.points.last().map(|p| &p.date).cmp(&a.points.last().map(|p| &p.date)));
    all
}

/// The discs in a folder that WinMint made, with the backup in them. Each is opened once: this is asked again and again.
pub fn discs_in(dir: &Path) -> Vec<Found> {
    type Known = Vec<(PathBuf, u64, Option<std::time::SystemTime>, Vec<Point>)>;
    static KNOWN: std::sync::Mutex<Known> = std::sync::Mutex::new(Vec::new());
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(l) = std::fs::read_dir(dir) else { return Vec::new() };
    let discs = l.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("iso")) && p.is_file());
    discs
        .filter_map(|path| {
            let m = path.metadata().ok()?;
            let (size, at) = (m.len(), m.modified().ok());
            let before = known().iter().find(|k| k.0 == path && k.1 == size && k.2 == at).map(|k| k.3.clone());
            let points = match before {
                Some(p) => p,
                None if iso::name_of(&path).as_deref() != Some(iso::OURS) => return None,
                None => {
                    let disc = iso::Disc::open(&path).ok()?;
                    let p: Vec<Point> = of(&disc.root().join(IMAGE_ON_DISC)).ok()?.into_iter().filter(|p| p.ours).collect();
                    let mut k = known();
                    k.retain(|k| k.0 != path);
                    k.push((path.clone(), size, at, p.clone()));
                    p
                }
            };
            (!points.is_empty()).then_some(Found { path, size, points, disc: true })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_that_is_not_running_is_named_by_its_own_facts() {
        let x = "<IMAGE INDEX=\"1\"><WINDOWS><ARCH>9</ARCH><EDITIONID>Professional</EDITIONID><VERSION><MAJOR>10</MAJOR><MINOR>0</MINOR><BUILD>26200</BUILD><SPBUILD>7462</SPBUILD></VERSION></WINDOWS></IMAGE>";
        assert_eq!(windows_of(x), "Windows 11 Pro (26200.7462)");
        assert_eq!(windows_of(&x.replace("26200", "19045").replace("Professional", "CoreSingleLanguage")), "Windows 10 Home (19045.7462)");
        assert_eq!(windows_of("<IMAGE></IMAGE>"), "Windows 10 (0.0)");
    }

    const RAW: &str = r#"<IMAGE><DIRCOUNT>9</DIRCOUNT><TOTALBYTES>123456789</TOTALBYTES><WINDOWS><ARCH>9</ARCH><LANGUAGES><LANGUAGE>tr-TR</LANGUAGE><DEFAULT>tr-TR</DEFAULT></LANGUAGES></WINDOWS><NAME>old</NAME></IMAGE>"#;

    fn facts<'a>(id: &'a str, recovery: bool, left: &'a [String]) -> Facts<'a> {
        Facts { id, recovery, name: "Temiz & hızlı <1>", date: "2026-12-30T11:05:00", computer: "MSI Ş", windows: "Windows 11 Pro 25H2 (26200.1)", left_out: left, finished: true }
    }

    #[test]
    fn what_is_said_is_read_again() {
        let left = vec!["wifi".to_string(), "browsers".into()];
        let one = describe(RAW, &facts("a1", false, &left)).replacen("<IMAGE>", "<IMAGE INDEX=\"1\">", 1);
        let two = describe(RAW, &facts("a1", true, &[])).replacen("<IMAGE>", "<IMAGE INDEX=\"2\">", 1);
        let p = read(&format!("<WIM><TOTALBYTES>5</TOTALBYTES>{one}{two}</WIM>"));
        assert_eq!(p.len(), 1, "the recovery environment is not a point of its own");
        assert_eq!(
            p[0],
            Point {
                index: 1, name: "Temiz & hızlı <1>".into(), date: "2026-12-30T11:05:00".into(), computer: "MSI Ş".into(), windows: "Windows 11 Pro 25H2 (26200.1)".into(),
                left_out: left, bytes: 123_456_789, language: "tr-TR".into(), recovery: 2, ours: true,
            }
        );
    }

    #[test]
    fn an_unfinished_one_does_not_show() {
        let x = describe(RAW, &Facts { finished: false, ..facts("a1", false, &[]) }).replacen("<IMAGE>", "<IMAGE INDEX=\"1\">", 1);
        assert!(read(&x).is_empty());
        let done = describe(&x, &facts("a1", false, &[]));
        assert_eq!(read(&done).len(), 1);
    }

    #[test]
    fn saying_it_twice_leaves_one() {
        let once = describe(RAW, &facts("a1", false, &[]));
        let twice = describe(&once, &facts("a1", false, &[]));
        assert_eq!(once, twice);
        assert_eq!(twice.matches("<WINMINT>").count(), 1);
        assert!(!twice.contains("old"));
    }

    #[test]
    fn a_setup_disc_has_its_editions() {
        let x = r#"<WIM><IMAGE INDEX="1"><NAME>Windows 11 Home</NAME><DISPLAYNAME>Windows 11 Home</DISPLAYNAME><TOTALBYTES>7</TOTALBYTES></IMAGE><IMAGE INDEX="6"><NAME>Windows 11 Pro</NAME></IMAGE></WIM>"#;
        let p = read(x);
        assert_eq!(p.iter().map(|p| (p.index, p.name.as_str(), p.ours)).collect::<Vec<_>>(), [(1, "Windows 11 Home", false), (6, "Windows 11 Pro", false)]);
    }
}
