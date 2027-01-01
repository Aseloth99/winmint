//! `WinMint.exe --cli <command>`: the work of the window for scripts and AI agents, without a window (the output contract
//! is in cli_io.rs). `run()` hands over to `from_env` before anything else.
//!
//! Nothing here erases a disk: putting a backup onto a disk and writing a USB drive exist only in the window, where a
//! person sees what is on the disk. What needs administrator rights says so (`needs_admin`) when it does not have them;
//! no question of Windows pops up from here.
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use wm_core::care::Care;
use wm_core::job::{Control, Ended, Event};
use wm_core::wire::Request;
use wm_core::{backup, clean, machine, traces, ventoy};

use crate::cli_io::{self, App, CliError, Command, Context, Fields, Opt};
use crate::jobs::{self, TOOL};
use crate::pc;

const PROGRAM: &str = "WinMint.exe";

/// Is this a command line run? Only with `--cli` as the very first argument: everything else starts the app.
pub fn requested(args: &[OsString]) -> bool {
    args.get(1).is_some_and(|a| a == "--cli")
}

/// `Some(exit code)` for a command line run, `None` to start the app as usual.
pub fn from_env() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().collect();
    if !requested(&args) {
        return None;
    }
    wm_core::lang::set_english(true);
    let rest: Vec<String> = args[2..].iter().map(|a| a.to_string_lossy().into_owned()).collect();
    Some(cli_io::main(&rest, &app()))
}

fn invalid(name: &str, what: &str, got: &str) -> CliError {
    CliError::usage("invalid_value", format!("Invalid value for {name}: {what} (got '{got}')"))
}

fn needed(c: &Context, key: &str, name: &str) -> Result<String, CliError> {
    let v = c.text(key).trim().to_string();
    if v.is_empty() { Err(CliError::usage("missing_option", format!("{name} is needed"))) } else { Ok(v) }
}

/// An absolute path, seen from the folder the command was started in.
fn path(text: &str) -> PathBuf {
    std::path::absolute(text).unwrap_or_else(|_| text.into())
}

fn folder(c: &Context, key: &str, name: &str) -> Result<PathBuf, CliError> {
    needed(c, key, name).map(|t| path(&t))
}

fn list(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// Runs a job here, with its progress as lines.
fn run(c: &Context, request: Request) -> Result<Fields, CliError> {
    if request.needs_admin() && !machine::elevated() {
        return Err(CliError::job("needs_admin", "This needs administrator rights: start the command from an elevated prompt."));
    }
    let title = request.title();
    let (tx, rx) = std::sync::mpsc::channel::<Event>();
    let control = Arc::new(Control::default());
    let (mine, tx) = (control.clone(), Mutex::new(tx));
    let work = std::thread::spawn(move || {
        request.run(mine, Arc::new(move |e| drop(tx.lock().map(|t| t.send(e)))), TOOL);
    });
    let mut steps: Vec<String> = vec![];
    let mut notes: Vec<Value> = vec![];
    let mut end = None;
    loop {
        if c.check().is_err() || !c.output_alive() && !c.has_result_file() {
            control.stop();
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::Plan { steps: s, .. }) => {
                c.progress(Fields::new().with("stage", "plan").with("steps", s.clone()));
                steps = s;
            }
            Ok(Event::Step { index, state, note }) => {
                let name = steps.get(index).cloned().unwrap_or_default();
                let state = serde_json::to_value(state).unwrap_or_default();
                c.progress(Fields::new().with("stage", "step").with("index", index).with("name", name.clone()).with("state", state.clone()).with("note", note.clone()));
                if !note.is_empty() && state != "running" {
                    notes.push(json!({"step": name, "state": state, "note": note}));
                }
            }
            Ok(Event::Percent { value }) => c.progress(Fields::new().with("stage", "progress").with("percent", (value * 10.0).round() / 10.0)),
            Ok(Event::End { how, text, path }) => end = Some((how, text, path)),
            Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = work.join();
    let (how, text, path) = end.ok_or_else(|| CliError::job("job_failed", "The job ended without a word."))?;
    let result = Fields::new().with("job", title).with("path", path).with("notes", notes);
    match how {
        Ended::Done => Ok(result.with("warned", false)),
        Ended::Warned => Ok(result.with("warned", true)),
        Ended::Stopped => Err(CliError::cancelled()),
        Ended::Failed => Err(CliError { data: result, ..CliError::job("job_failed", text) }),
    }
}

// ------------------------------------------------------------------------------------------------- the commands

fn info(_: &Context) -> Result<Fields, CliError> {
    Ok(Fields::new().with("computer", pc::pc()).with("administrator", machine::elevated()))
}

fn disks(_: &Context) -> Result<Fields, CliError> {
    Ok(Fields::new().with("disks", pc::disks_for(false, None, 0)).with("health", json!(wm_core::health::all())))
}

fn copy_to_ventoy(c: &Context) -> Result<Fields, CliError> {
    let iso = folder(c, "iso", "--iso")?;
    let want = c.text("drive").trim_end_matches(['\\', ':']).to_uppercase();
    let all: Vec<_> = ventoy::sticks().into_iter().filter(|s| want.is_empty() || s.drive.letter.trim_end_matches(':') == want).collect();
    let [stick] = &all[..] else {
        return Err(match all.len() {
            0 => CliError::job("no_ventoy", "No Ventoy drive is plugged in (or not at this letter)."),
            _ => CliError::usage("missing_option", format!("There is more than one Ventoy drive: say which with --drive ({}).", all.iter().map(|s| s.drive.letter.as_str()).collect::<Vec<_>>().join(", "))),
        });
    };
    let same = match (c.flag("replace"), c.flag("replace_first"), c.flag("both")) {
        (false, false, false) => ventoy::Same::Ask,
        (true, false, false) => ventoy::Same::Replace,
        (_, true, false) => ventoy::Same::ReplaceFirst,
        (false, false, true) => ventoy::Same::Both,
        _ => return Err(CliError::usage("invalid_value", "--both excludes --replace and --replace-first.")),
    };
    run(c, Request::Ventoy(ventoy::Ask { iso, stick: wm_core::disks::Chosen { number: stick.number, mark: stick.mark.clone() }, same }))
}

fn backups(c: &Context) -> Result<Fields, CliError> {
    let found = match c.text("folder") {
        "" => jobs::backups(&crate::config::Config::open().get("places").as_array().into_iter().flatten().filter_map(|p| p.as_str()).map(PathBuf::from).collect::<Vec<_>>()),
        f => [wm_core::points::in_folder(&path(f)), wm_core::points::discs_in(&path(f))].concat(),
    };
    Ok(Fields::new().with("files", serde_json::to_value(found).unwrap_or_default()))
}

fn back_up(c: &Context) -> Result<Fields, CliError> {
    let file = needed(c, "file", "--file")?;
    if !backup::good_name(&file) {
        return Err(invalid("--file", "a file name without its ending", &file));
    }
    let leave_out = list(c.text("leave_out"));
    if let Some(bad) = leave_out.iter().find(|k| !traces::ALL.contains(&k.as_str())) {
        return Err(invalid("--leave-out", &format!("any of {}", traces::ALL.join(", ")), bad));
    }
    let source = c.text("source").to_uppercase();
    let ask = backup::Ask {
        source: if source.is_empty() { machine::system_drive() } else { source },
        folder: folder(c, "folder", "--folder")?,
        name: Some(c.text("name").to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| file.clone()),
        file,
        make: if c.flag("disc") { backup::Make::Disc } else { backup::Make::Image },
        add: c.flag("add"),
        small: !c.flag("fast"),
        check: !c.flag("no_check"),
        recovery: true,
        leave_out,
        setup: None,
    };
    run(c, Request::Backup(ask))
}

fn clean_iso(c: &Context) -> Result<Fields, CliError> {
    let some = |key: &str| Some(c.text(key).to_string()).filter(|t| !t.is_empty());
    let ask = clean::Ask {
        iso: folder(c, "iso", "--iso")?,
        folder: folder(c, "folder", "--folder")?,
        file: needed(c, "file", "--file")?,
        region: some("region").unwrap_or_else(machine::region),
        time_zone: some("time_zone").unwrap_or_else(machine::time_zone),
        account: some("account"),
        computer: some("computer"),
        old_computer: c.flag("old_computer"),
        privacy: !c.flag("no_privacy"),
        no_encryption: c.flag("no_encryption"),
        without: if c.flag("no_extras") { clean::APPS.iter().map(|s| s.to_string()).collect() } else { vec![] },
        programs: list(c.text("programs")),
        drivers: list(c.text("drivers")).iter().map(|d| path(d)).collect(),
        check: !c.flag("no_check"),
    };
    run(c, Request::Clean(ask))
}

const CARE: &[&str] = &[
    "files", "disk", "boot-look", "boot", "recovery", "network", "restore-point", "clean-old", "update-reset", "update-pause", "programs", "store", "drivers-save", "drivers-add", "defender-on", "scan", "fast-start-on",
    "fast-start-off", "battery",
];

fn care(c: &Context) -> Result<Fields, CliError> {
    let what = c.args[0].to_lowercase();
    let windows = Some(c.text("windows").to_uppercase()).filter(|w| !w.is_empty()).unwrap_or_else(machine::system_drive);
    let job = match what.as_str() {
        "files" => Care::Files { windows },
        "disk" => Care::Disk { windows },
        "boot-look" => Care::BootLook { windows },
        "boot" => Care::Boot { windows },
        "recovery" => Care::Recovery,
        "network" => Care::Network,
        "restore-point" => Care::RestorePoint,
        "clean-old" => Care::CleanOld,
        "update-reset" => Care::UpdateReset,
        "update-pause" => Care::UpdatePause { days: c.integer("days") as u32 },
        "programs" => Care::Programs,
        "store" => Care::Store,
        "drivers-save" => Care::DriversSave { folder: folder(c, "folder", "--folder")? },
        "drivers-add" => Care::DriversAdd { folder: folder(c, "folder", "--folder")? },
        "defender-on" => Care::DefenderOn,
        "scan" => Care::Scan { folder: folder(c, "folder", "--folder")? },
        "fast-start-on" => Care::FastStart { on: true },
        "fast-start-off" => Care::FastStart { on: false },
        "battery" => Care::Battery { file: folder(c, "folder", "--folder")?.join("battery-report.html") },
        _ => return Err(invalid("the job", &format!("one of {}", CARE.join(", ")), &what)),
    };
    run(c, Request::Care(job))
}

fn app() -> App {
    let p = PROGRAM;
    const PROGRESS: &str = "Progress lines: stage=plan (steps[]), stage=step (index, name, state running|done|warned|failed, note), stage=progress (percent). Result: job, path (the file or folder that was made, or null), \
warned (it finished, but a note is worth reading), notes[]. ";
    let backup = Command {
        options: vec![
            Opt::text("--folder", "FOLDER", "Where the backup goes. Needed."),
            Opt::text("--file", "NAME", "The file's name without its ending. Needed. A taken name gets a number, unless --add is given."),
            Opt::text("--name", "TEXT", "What this point in time is called. Default: the file's name."),
            Opt::text("--source", "DRIVE", "The Windows to back up, for example C:. Default: the running one."),
            Opt::flag("--add", "Add a point to the existing NAME.wim; only what is new takes room."),
            Opt::flag("--disc", "Write a disc (.iso) that starts a computer and puts the backup on its disk, instead of a .wim."),
            Opt::text("--leave-out", "KINDS", "Personal things that stay out, separated by commas: wifi, networks, bluetooth, history, browsers, passwords, remote, chats, ai, files, captures, temp, logs. Default: none."),
            Opt::flag("--fast", "Pack less: faster, about a third bigger."),
            Opt::flag("--no-check", "Do not read the backup back at the end."),
        ],
        examples: vec![
            format!("{p} --cli backup --folder \"D:\\Backups\" --file Laptop --name \"Before the holidays\""),
            format!("{p} --cli backup --folder \"D:\\Backups\" --file Laptop --add --name \"After the update\""),
            format!("{p} --cli backup --folder \"D:\\Discs\" --file Laptop --disc --leave-out temp,logs --result result.json"),
        ],
        result: "See help. Needs administrator rights.",
        ..Command::new("backup", "Back up a running or another Windows on this computer: programs, settings and files.", back_up)
    };
    let clean = Command {
        options: vec![
            Opt::text("--iso", "FILE", "Microsoft's own Windows ISO. Needed; it is not changed."),
            Opt::text("--folder", "FOLDER", "Where the new ISO goes. Needed."),
            Opt::text("--file", "NAME", "Its name without the ending. Needed."),
            Opt::text("--region", "ID", "Dates, numbers and keyboard, for example tr-TR. Default: this computer's."),
            Opt::text("--time-zone", "ID", "Windows' id of a time zone, for example \"Turkey Standard Time\". Default: this computer's."),
            Opt::text("--account", "NAME", "Make this local account, without a password. Default: Windows asks."),
            Opt::text("--computer", "NAME", "The computer's name. Default: Windows makes one up."),
            Opt::flag("--old-computer", "Let Windows 11 onto a computer Microsoft does not list."),
            Opt::flag("--no-privacy", "Keep Windows' own privacy defaults (otherwise: no advertising id, no suggestions, the least diagnostic data)."),
            Opt::flag("--no-encryption", "Windows does not encrypt the disk by itself."),
            Opt::flag("--no-extras", "Take out the apps that come with Windows and that it does not need (Solitaire, News, Xbox, Teams ...)."),
            Opt::text("--programs", "IDS", "winget ids, separated by commas, that are installed at the first sign-in."),
            Opt::text("--drivers", "FOLDERS", "Folders with drivers (.inf), separated by commas, that go in with Windows."),
            Opt::flag("--no-check", "Do not read the ISO back at the end."),
        ],
        examples: vec![format!("{p} --cli clean-iso --iso \"D:\\Win11.iso\" --folder \"D:\\Discs\" --file Clean --account Deniz --programs 7zip.7zip,Mozilla.Firefox")],
        result: "See help. Needs no administrator rights. The disk question of Windows Setup is never answered by it.",
        ..Command::new("clean-iso", "Make a Windows install ISO that asks as little as possible, out of Microsoft's own.", clean_iso)
    };
    let ventoy = Command {
        options: vec![
            Opt::text("--iso", "FILE", "The ISO. Needed."),
            Opt::text("--drive", "LETTER", "Which Ventoy drive, where more than one is plugged in, for example E."),
            Opt::flag("--replace", "A file of the same name on it gives way once the new one is copied and checked. Without one of these three nothing is copied then."),
            Opt::flag("--replace-first", "The same, and where there is no room for both, the old one is erased before the new one is copied."),
            Opt::flag("--both", "A file of the same name stays; the new one gets a number."),
        ],
        examples: vec![format!("{p} --cli ventoy --iso \"D:\\Discs\\Mine.iso\"")],
        result: "See help. Erases nothing else, needs no administrator rights, and reads the copy back.",
        ..Command::new("ventoy", "Copy an ISO onto a Ventoy drive.", copy_to_ventoy)
    };
    let care = Command {
        arguments: "<job>",
        arguments_help: "files (system files), disk (check the disk), boot-look, boot (repair the boot files), recovery, network, restore-point, clean-old, update-reset, update-pause, programs, store, drivers-save, drivers-add, \
defender-on, scan, fast-start-on, fast-start-off, battery.",
        min_args: 1,
        max_args: Some(1),
        options: vec![
            Opt::text("--windows", "DRIVE", "files, disk, boot-look, boot: another Windows than the running one, for example D:."),
            Opt::text("--folder", "FOLDER", "drivers-save, battery: where to; drivers-add: the drivers; scan: what is scanned."),
            Opt::integer("--days", "N", "update-pause: for how long, 0 = go on with updates.", 0, 365, 35),
        ],
        examples: vec![format!("{p} --cli care files"), format!("{p} --cli care drivers-save --folder \"D:\\Drivers\""), format!("{p} --cli care update-pause --days 30")],
        result: "See help. All but scan and battery need administrator rights.",
        ..Command::new("care", "One of the repairs, updates and tools of the window.", care)
    };
    App {
        name: crate::NAME,
        version: env!("CARGO_PKG_VERSION"),
        program: PROGRAM,
        description: "Backs up a Windows, makes discs that start a computer, and looks after Windows.",
        commands: vec![
            Command { result: "computer (model, windows, drives[], now: what is on or off), administrator.", ..Command::new("info", "What this computer is and how its Windows stands.", info) },
            Command { result: "disks[] (number, model, bus, size, parts[], ours = Windows runs from it); health[] (number, letters[], state = good/warn/bad/unknown, notes[], temp in °C, used = per cent of its life, hours, written in bytes): only the disks that say something of themselves.", ..Command::new("disks", "The disks of this computer, and how they are.", disks) },
            Command {
                options: vec![Opt::text("--folder", "FOLDER", "Only this folder. Default: the folders the window knows and the top of every disk.")],
                result: "files[] (path, size, points[]: index, name, date, computer, windows, bytes, leftOut[]).",
                ..Command::new("backups", "The backups that are there.", backups)
            },
            backup,
            clean,
            ventoy,
            care,
        ],
        notes: vec![
            PROGRESS,
            "Putting a backup onto a disk and writing a USB drive erase a disk: they exist only in the window.",
            "Ctrl+C stops a job; what was half done is taken back first.",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_io::{Collected, Interrupts, RunState};

    fn cli(args: &[&str]) -> (i32, Vec<Value>) {
        let out = Collected::new();
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let code = cli_io::run(&argv, &app(), &out, &Interrupts::new(), &Mutex::new(RunState::default()));
        (code, out.objects())
    }

    #[test]
    fn it_answers_what_this_computer_is() {
        let (code, l) = cli(&["info"]);
        assert_eq!(code, 0, "{l:?}");
        assert!(l[0]["computer"]["windows"]["name"].is_string() && l[0]["administrator"].is_boolean());
        let (code, l) = cli(&["disks"]);
        assert!(code == 0 && !l[0]["disks"].as_array().unwrap().is_empty());
        let empty = std::env::temp_dir().join(format!("wm_cli_{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        let (code, l) = cli(&["backups", "--folder", &empty.display().to_string()]);
        assert_eq!((code, l[0]["files"].as_array().unwrap().len()), (0, 0));
        let _ = std::fs::remove_dir_all(empty);
    }

    #[test]
    fn wrong_options_end_before_anything_happens() {
        for args in [
            &["backup"][..], &["backup", "--folder", "D:\\"], &["backup", "--folder", "D:\\", "--file", "a/b"], &["backup", "--folder", "D:\\", "--file", "a", "--leave-out", "yok"], &["care"], &["care", "erase"],
            &["care", "drivers-add"], &["care", "update-pause", "--days", "900"], &["clean-iso", "--iso", "x.iso"], &["ventoy"], &["deploy"], &["usb"],
        ] {
            let (code, lines) = cli(args);
            assert_eq!((code, lines.len()), (2, 1), "{args:?} {lines:?}");
        }
    }

    #[test]
    fn without_rights_it_says_so_and_asks_nobody() {
        if machine::elevated() {
            return;
        }
        for args in [&["care", "files"][..], &["backup", "--folder", "D:\\", "--file", "a"]] {
            let (code, l) = cli(args);
            assert_eq!((code, l.last().unwrap()["error"]["code"].as_str()), (1, Some("needs_admin")), "{args:?}");
        }
    }

    #[test]
    fn a_job_that_fails_says_why() {
        let (code, l) = cli(&["clean-iso", "--iso", "Z:\\yok.iso", "--folder", &std::env::temp_dir().display().to_string(), "--file", "a"]);
        let last = l.last().unwrap();
        assert_eq!((code, last["error"]["code"].as_str()), (1, Some("job_failed")), "{last}");
        assert!(l.iter().any(|x| x["stage"] == "plan") && last["error"]["message"].as_str().unwrap().len() > 10);
    }

    #[test]
    fn every_command_describes_itself() {
        let (code, lines) = cli(&["help"]);
        assert_eq!((code, lines[0]["commands"].as_array().unwrap().len() >= 6), (0, true));
        let raw = |s: &str| requested(&s.split(' ').map(OsString::from).collect::<Vec<_>>());
        assert!(raw("x.exe --cli help") && !raw("x.exe --minimized --cli") && !raw("x.exe"));
    }
}
