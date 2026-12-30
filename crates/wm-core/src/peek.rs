//! Shows a backup as a folder, to take single files out of it. Nothing in it can be changed.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::backup::Bar;
use crate::fail::{Fail, Res, io};
use crate::job::{Run, Step, step};
use crate::lang::t;
use crate::undo::{Undo, WORK};
use crate::wim::{Quiet, Wim};
use crate::{machine, points, safe};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub image: PathBuf,
    pub index: u32,
}

#[derive(Default)]
struct Work {
    dir: PathBuf,
}

pub struct State {
    ask: Ask,
    work: Work,
}

impl State {
    pub fn new(ask: Ask) -> State {
        State { ask, work: Work::default() }
    }
}

fn look(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let p = points::of(&a.image)?.into_iter().find(|p| p.index == a.index).ok_or(Fail::key("no_point"))?;
    let work = PathBuf::from(format!("{}\\{WORK}", machine::system_drive()));
    run.undo.later(Undo::WorkDir { path: work.clone() })?;
    // (the user's own Explorer has to get in; every file in the backup keeps its own rights)
    safe::open_work_folder(&work)?;
    std::fs::create_dir(work.join("temp")).map_err(io("work_dir"))?;
    run.note(p.name);
    w.dir = work;
    Ok(())
}

/// Opens it, and stays until the user is finished with it.
fn show(a: &Ask, w: &Work, run: &Run) -> Res<()> {
    let at = w.dir.join("yedek");
    std::fs::create_dir(&at).map_err(io("work_dir"))?;
    let wim = Wim::open_to_show(&a.image, &w.dir.join("temp"))?;
    let image = wim.image(a.index)?;
    let later = run.undo.later(Undo::Mounted { dir: at.clone() })?;
    run.doing(t("Klasör gibi açılıyor. Bütün bir Windows'ta birkaç dakika sürebilir.", "Opening it like a folder. With a whole Windows that may take a few minutes."));
    image.mount(&at, false, &Bar(run, 0.0, 100.0))?;
    run.ready(&at);
    // (Windows lets the folder be written into and throws that away at the end: a document saved there would be lost)
    run.note(t(
        "İstediğiniz dosyayı kopyalayıp başka bir yere yapıştırın. Bu klasörde kaydettikleriniz yedeğe geçmez, kapatınca silinir.",
        "Copy the files you want to another place. Whatever you save in this folder does not go into the backup and is deleted when you close it.",
    ));
    while !run.control.stopped() {
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    run.note(t("Kapatılıyor. Bu da birkaç dakika sürebilir.", "Closing. That may take a few minutes too."));
    image.unmount(&Quiet)?;
    run.undo.forget(later)?;
    run.note(t("Yedek kapandı, içinde hiçbir şey değişmedi", "The backup is closed; nothing in it has changed"));
    Ok(())
}

pub fn steps() -> Vec<Step<State>> {
    vec![
        step(t("Ön kontrol", "First checks"), 1.0, |s: &mut State, r| look(&s.ask, &mut s.work, r)),
        step(t("Yedeğin içi", "Inside the backup"), 9.0, |s: &mut State, r| show(&s.ask, &s.work, r)).until_stopped(),
    ]
}
