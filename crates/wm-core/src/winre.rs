//! The recovery environment (Winre.wim): where this Windows keeps it.
use std::path::PathBuf;

use crate::disks;
use crate::fail::{Fail, Res};
use crate::job::Run;
use crate::tools::{self, Says};

/// `\\?\GLOBALROOT\device\harddisk0\partition4\Recovery\WindowsRE` out of what reagentc says, in any language.
fn folder_in(line: &str) -> Option<PathBuf> {
    let at = line.to_lowercase().find(r"\\?\globalroot")?;
    Some(PathBuf::from(line[at..].trim()))
}

/// The file, from the recovery partition or (where it is switched off) from the Windows folder. Nothing is changed.
pub fn find(run: &Run) -> Res<PathBuf> {
    let mut at = None;
    // (without the tool the usual places are left)
    if let Err(e) = tools::run(run, "reagentc.exe", &["/info"], Says::Oem, &mut |l| at = at.take().or_else(|| folder_in(l))) {
        run.check()?;
        run.line(format!("  ! {}", e.say()));
    }
    let mut places: Vec<PathBuf> = at.into_iter().collect();
    places.push(tools::system("Recovery"));
    for d in disks::list().iter().filter(|d| d.ours) {
        places.extend(d.parts.iter().filter(|p| p.kind == disks::Kind::Recovery).map(|p| disks::inside(d.number, p.number).join(r"Recovery\WindowsRE")));
    }
    // (a hidden system file: its folder knows it, `is_file` too)
    places.into_iter().map(|p| p.join("Winre.wim")).find(|f| f.symlink_metadata().is_ok_and(|m| m.is_file())).ok_or(Fail::key("recovery_missing"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_place_is_found_in_any_language() {
        let l = r"    Windows RE konumu:        \\?\GLOBALROOT\device\harddisk0\partition4\Recovery\WindowsRE";
        assert_eq!(super::folder_in(l).unwrap().to_str(), Some(r"\\?\GLOBALROOT\device\harddisk0\partition4\Recovery\WindowsRE"));
        assert_eq!(super::folder_in("Windows RE status: Disabled"), None);
    }
}
