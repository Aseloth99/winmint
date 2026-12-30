//! What of a person is on a computer beside the programs: left out of an image that others will use. Every kind has its
//! switch; the words for them are the page's (`i18n.ts`, `trace_<id>`).
use std::path::{Path, PathBuf};

use crate::exclude::Exclude;
use crate::fail::{Res, io};
use crate::hive::Hive;
use crate::job::Run;

/// The kinds, in the order they are shown.
pub const ALL: [&str; 13] =
    ["wifi", "networks", "bluetooth", "history", "browsers", "passwords", "remote", "chats", "ai", "files", "captures", "temp", "logs"];

/// Never in an image: Windows makes them anew, or they belong to this disk only.
const NEVER: &[&str] = &[
    r"\$ntfs.log", r"\hiberfil.sys", r"\pagefile.sys", r"\swapfile.sys", r"\DumpStack.log", r"\DumpStack.log.tmp", r"\System Volume Information",
    r"\$Recycle.Bin", r"\RECYCLER", r"\Windows\CSC", r"\Windows.old", r"\$WINDOWS.~BT", r"\$Windows.~WS", r"\$WinREAgent", r"\$GetCurrent", r"\WinMint_Work", r"\ImajAtolyesi_gecici",
];

/// Under every user's folder.
fn of_a_user(id: &str) -> &'static [&'static str] {
    match id {
        "history" => &[
            r"\AppData\Local\Microsoft\Windows\Clipboard", r"\AppData\Local\ConnectedDevicesPlatform", r"\AppData\Roaming\Microsoft\Windows\Recent\*",
            r"\AppData\Roaming\Microsoft\Windows\PowerShell\PSReadLine", r"\AppData\Local\Microsoft\Windows\Notifications\*", r"\AppData\Local\CoreAIPlatform.00",
            r"\AppData\Local\Packages\Microsoft.WindowsNotepad_*\LocalState\TabState\*", r"\AppData\Local\Packages\Microsoft.WindowsNotepad_*\LocalState\WindowState\*",
            r"\AppData\Roaming\Microsoft\Office\Recent\*", r"\AppData\Roaming\Notepad++\backup\*", r"\AppData\Roaming\Notepad++\session.xml",
            r"\.bash_history", r"\.python_history", r"\.node_repl_history", r"\.sqlite_history", r"\.psql_history", r"\.lesshst", r"\.viminfo", r"\_viminfo", r"\.wget-hsts",
        ],
        "networks" => &[r"\AppData\Roaming\Microsoft\Network\Connections\Pbk", r"\OpenVPN\config\*", r"\AppData\Roaming\OpenVPN Connect", r"\AppData\Local\NordVPN", r"\AppData\Local\ProtonVPN"],
        "browsers" => &[
            r"\AppData\Local\Google\Chrome\User Data", r"\AppData\Local\Microsoft\Edge\User Data", r"\AppData\Local\BraveSoftware\Brave-Browser\User Data",
            r"\AppData\Local\Vivaldi\User Data", r"\AppData\Local\Yandex\YandexBrowser\User Data", r"\AppData\Local\Chromium\User Data", r"\AppData\Local\Arc\User Data",
            r"\AppData\Local\Packages\TheBrowserCompany.*", r"\AppData\Roaming\Opera Software", r"\AppData\Local\Opera Software", r"\AppData\Roaming\Mozilla\Firefox",
            r"\AppData\Local\Mozilla\Firefox", r"\AppData\Roaming\zen", r"\AppData\Local\zen", r"\AppData\Roaming\LibreWolf", r"\AppData\Local\Microsoft\Windows\INetCache",
            r"\AppData\Local\Microsoft\Windows\INetCookies", r"\AppData\Local\Microsoft\Windows\WebCache", r"\AppData\Local\Microsoft\Windows\History",
        ],
        "passwords" => &[
            r"\AppData\Local\Microsoft\Credentials", r"\AppData\Roaming\Microsoft\Credentials", r"\AppData\Local\Microsoft\Vault", r"\AppData\Roaming\Microsoft\Vault",
            r"\AppData\Local\Microsoft\TokenBroker", r"\AppData\Local\Microsoft\Office\16.0\Licensing", r"\AppData\Local\Microsoft\OneAuth", r"\AppData\Local\Microsoft\IdentityCache",
            r"\AppData\Local\Packages\Microsoft.AAD.BrokerPlugin_*", r"\AppData\Local\Packages\Microsoft.AccountsControl_*", r"\.ssh", r"\.gnupg", r"\.aws", r"\.azure", r"\.kube",
            r"\.docker", r"\.git-credentials", r"\.gitconfig", r"\.netrc", r"\_netrc", r"\.config\gh", r"\.config\gcloud", r"\AppData\Roaming\gcloud", r"\.npmrc", r"\.pypirc", r"\AppData\Roaming\GitHub CLI", r"\AppData\Roaming\gnupg", r"\AppData\Local\1Password",
            r"\AppData\Roaming\Bitwarden", r"\AppData\Roaming\KeePass", r"\AppData\Local\KeePassXC", r"\AppData\Roaming\KeePassXC",
        ],
        "remote" => &[
            r"\AppData\Roaming\RustDesk", r"\AppData\Roaming\AnyDesk", r"\AppData\Roaming\Parsec", r"\AppData\Roaming\TeamViewer", r"\AppData\Local\TeamViewer",
            r"\AppData\Roaming\TransferTCP", r"\AppData\Roaming\DuoScreen", r"\AppData\Local\DuoScreen", r"\AppData\Local\Moonlight Game Streaming Project",
            r"\AppData\Roaming\FileZilla", r"\AppData\Roaming\Tailscale", r"\AppData\Local\Tailscale",
        ],
        "chats" => &[
            r"\AppData\Local\Packages\*.WhatsAppDesktop_*", r"\AppData\Local\WhatsApp", r"\AppData\Roaming\WhatsApp", r"\AppData\Roaming\Telegram Desktop\tdata", r"\AppData\Roaming\discord",
            r"\AppData\Roaming\Signal", r"\AppData\Roaming\Slack", r"\AppData\Local\Packages\MSTeams_*", r"\AppData\Roaming\Microsoft\Teams", r"\AppData\Roaming\Zoom",
            r"\AppData\Roaming\Thunderbird", r"\AppData\Local\Thunderbird", r"\AppData\Local\Microsoft\Outlook", r"\AppData\Local\Microsoft\Olk",
            r"\AppData\Local\Packages\microsoft.windowscommunicationsapps_*", r"\AppData\Local\Comms", r"\AppData\Roaming\Skype",
        ],
        "ai" => &[
            r"\.claude", r"\.claude.json", r"\AppData\Roaming\Claude", r"\AppData\Local\Claude", r"\AppData\Local\Claude-3p", r"\AppData\Local\Claude-Data",
            r"\AppData\Local\claude-cli-nodejs", r"\AppData\Local\Packages\Claude_*", r"\.codex", r"\.gemini", r"\AppData\Roaming\Cursor\User", r"\AppData\Local\Packages\OpenAI.*",
        ],
        "files" => &[
            r"\Documents\*", r"\Pictures\*", r"\Videos\*", r"\Music\*", r"\Desktop\*", r"\Downloads\*", r"\OneDrive*", r"\Google Drive*", r"\Dropbox*", r"\iCloudDrive*",
            r"\Saved Games\*", r"\Contacts\*", r"\Favorites\*", r"\3D Objects\*", r"\AppData\Local\Microsoft\OneDrive\settings", r"\AppData\Local\Microsoft\OneDrive\logs", r"\AppData\Local\Microsoft\Office\UnsavedFiles\*",
            r"\AppData\Local\Microsoft\Office\*\OfficeFileCache", r"\AppData\Roaming\Microsoft\Word\*", r"\AppData\Roaming\Microsoft\Excel\*", r"\AppData\Roaming\Microsoft\PowerPoint\*",
            r"\AppData\Local\Packages\Microsoft.MicrosoftStickyNotes_*\LocalState\*",
        ],
        "captures" => &[
            r"\Pictures\Screenshots\*", r"\Videos\Captures\*", r"\Videos\Screen Recordings\*", r"\AppData\Local\Packages\Microsoft.ScreenSketch_*\TempState\*", r"\AppData\Local\Packages\MicrosoftWindows.Client.CBS_*\TempState\ScreenClip\*",
        ],
        "temp" => &[
            r"\AppData\Local\Temp\*", r"\AppData\Local\CrashDumps", r"\AppData\Local\Microsoft\Windows\Explorer\thumbcache_*.db", r"\AppData\Local\Microsoft\Windows\Explorer\iconcache_*.db",
        ],
        _ => &[],
    }
}

/// For the whole computer.
fn of_the_computer(id: &str) -> &'static [&'static str] {
    match id {
        "wifi" => &[r"\ProgramData\Microsoft\Wlansvc\Profiles\Interfaces"],
        "networks" => &[
            r"\ProgramData\Microsoft\Network\Connections\Pbk", r"\Program Files\WireGuard\Data", r"\Program Files\OpenVPN\config\*", r"\Program Files\OpenVPN\config-auto\*",
        ],
        // (the search index knows the words in every document and mail; Windows makes it anew)
        "history" => &[r"\ProgramData\Microsoft\Search\Data\Applications\Windows\*", r"\Windows\System32\sru\*"],
        "files" => &[
            r"\ProgramData\Microsoft\Search\Data\Applications\Windows\*", r"\Users\Public\Documents\*", r"\Users\Public\Pictures\*", r"\Users\Public\Videos\*", r"\Users\Public\Music\*",
            r"\Users\Public\Downloads\*",
        ],
        "passwords" => &[
            r"\Windows\System32\config\systemprofile\AppData\Local\Microsoft\Credentials", r"\Windows\System32\config\systemprofile\AppData\Local\Microsoft\Vault",
            r"\ProgramData\Microsoft\Vault\*", r"\ProgramData\ssh\ssh_host_*",
        ],
        "remote" => &[
            r"\ProgramData\AnyDesk", r"\ProgramData\Tailscale", r"\ProgramData\RustDesk Server", r"\Windows\ServiceProfiles\LocalService\AppData\Roaming\RustDesk",
            r"\Windows\System32\config\systemprofile\AppData\Roaming\RustDesk", r"\Program Files\Sunshine\config", r"\ProgramData\Parsec",
        ],
        "ai" => &[r"\ProgramData\Claude"],
        "temp" => &[r"\Windows\Temp\*", r"\Windows\Prefetch\*", r"\Windows\SoftwareDistribution\Download\*"],
        "logs" => &[
            r"\Windows\System32\winevt\Logs\*.evtx", r"\Windows\Logs\CBS\*", r"\Windows\Logs\DISM\*", r"\Windows\Panther\*", r"\Windows\LiveKernelReports\*", r"\Windows\Minidump\*",
            r"\Windows\MEMORY.DMP", r"\ProgramData\Microsoft\Windows\WER\ReportArchive\*", r"\ProgramData\Microsoft\Windows\WER\ReportQueue\*",
        ],
        _ => &[],
    }
}

/// The people's folders on that Windows, also one that belongs to nobody any more ("Ada.old"): better a rule too many than
/// somebody's files in the image.
pub fn people(root: &Path) -> Res<Vec<String>> {
    let users = root.join("Users");
    let l = match std::fs::read_dir(&users) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        l => l.map_err(|e| io("file_read")(e).with(users.display()))?,
    };
    let mut all = Vec::new();
    for e in l {
        let e = e.map_err(|e| io("file_read")(e).with(users.display()))?;
        let name = e.file_name().to_string_lossy().into_owned();
        let folder = e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink());
        if folder && !["Default", "Public", "All Users", "Default User"].contains(&name.as_str()) {
            all.push(name);
        }
    }
    all.sort();
    Ok(all)
}

/// Those of them who can sign in, for the page.
pub fn accounts(root: &Path) -> Vec<String> {
    let mut all = people(root).unwrap_or_default();
    all.retain(|p| !root.join("Users").join(p).join("NTUSER.DAT").symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound));
    all
}

/// What people keep right under their own folder, beside Windows' own places in it: projects, a note. (Programs keep
/// their settings there too, under names that begin with a dot, and a few put themselves there.) As paths in the image.
pub fn loose(root: &Path, people: &[String]) -> Vec<String> {
    const STAYS: &[&str] = &[
        "appdata", "contacts", "desktop", "documents", "downloads", "favorites", "links", "music", "pictures", "saved games", "searches", "videos", "3d objects", "scoop", "miniconda3", "anaconda3", "miniforge3", "mambaforge",
    ];
    let mut all = Vec::new();
    for p in people {
        let at = format!(r"\Users\{p}");
        let Ok(l) = std::fs::read_dir(root.join(&at[1..])) else {
            // (nobody can look into it, so nobody can say what is in it)
            all.push(at);
            continue;
        };
        for e in l.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let low = name.to_lowercase();
            let link = e.file_type().is_ok_and(|t| t.is_symlink());
            if !link && !low.starts_with('.') && !low.starts_with("ntuser") && !STAYS.contains(&low.as_str()) {
                all.push(format!(r"{at}\{name}"));
            }
        }
    }
    all.sort();
    all
}

/// Folders right under C:\\ that are neither Windows' nor a program's: nothing leaves them out of a backup.
pub fn other_folders(root: &Path) -> Vec<String> {
    const KNOWN: &[&str] = &[
        "windows", "program files", "program files (x86)", "programdata", "users", "perflogs", "recovery", "documents and settings", "system volume information", "config.msi", "msocache", "boot", "efi", "inetpub", "intel", "amd",
        "nvidia", "drivers", "temp", "windows.old", "xboxgames", "onedrivetemp", "esd", "hp", "swsetup", "dell", "system.sav", "winmint_work",
    ];
    let mut all: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with(['$', '.']) && !KNOWN.contains(&n.to_lowercase().as_str()))
        .collect();
    all.sort_by_key(|n| n.to_lowercase());
    all
}

/// What stays out of the image: always, and because of these kinds. (The registry files that are cleaned go in later,
/// as clean copies: what was in them before is never in the image.)
pub fn exclude(kinds: &[String], people: &[String]) -> Exclude {
    let mut rules: Vec<String> = NEVER.iter().map(|s| s.to_string()).collect();
    for k in kinds {
        rules.extend(of_the_computer(k).iter().map(|s| s.to_string()));
        for p in people {
            rules.extend(of_a_user(k).iter().map(|r| format!(r"\Users\{p}{r}")));
        }
    }
    for (_, file) in registry(kinds, people) {
        rules.extend([format!("{file}.LOG*"), format!("{file}{{*"), file]);
    }
    if in_registry(kinds) {
        rules.push(r"\Windows\System32\config\RegBack\*".into());
    }
    Exclude::new(rules)
}

/// Do these kinds leave something in the registry too?
pub fn in_registry(kinds: &[String]) -> bool {
    !registry(kinds, &[]).is_empty() || kinds.iter().any(|k| OF_A_USER.contains(&k.as_str()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Which {
    System,
    Software,
    /// A person's own (NTUSER.DAT).
    User,
    /// Its second half (UsrClass.dat).
    Classes,
}

const OF_A_USER: [&str; 3] = ["history", "passwords", "remote"];

/// The registry files with something of these kinds in them, as paths in the image.
fn registry(kinds: &[String], people: &[String]) -> Vec<(Which, String)> {
    let any = |of: &[&str]| kinds.iter().any(|k| of.contains(&k.as_str()));
    let mut all = Vec::new();
    if any(&["bluetooth"]) {
        all.push((Which::System, r"\Windows\System32\config\SYSTEM".to_string()));
    }
    if any(&["networks", "passwords", "remote"]) {
        all.push((Which::Software, r"\Windows\System32\config\SOFTWARE".to_string()));
    }
    for p in people {
        if any(&OF_A_USER) {
            all.push((Which::User, format!(r"\Users\{p}\NTUSER.DAT")));
        }
        if any(&["history"]) {
            all.push((Which::Classes, format!(r"\Users\{p}\AppData\Local\Microsoft\Windows\UsrClass.dat")));
        }
    }
    all
}

fn clean(which: Which, h: &Hive, on: &dyn Fn(&str) -> bool) -> Res<()> {
    let delete = |at: &str, keys: &[&str]| keys.iter().try_for_each(|k| h.delete(&format!(r"{at}\{k}")));
    const SHELL: &str = r"Microsoft\Windows\Shell";
    match which {
        Which::System => {
            let set = h.control_set();
            for k in ["Devices", "Keys", "LocalServices"] {
                h.clear(&format!(r"{set}\Services\BTHPORT\Parameters\{k}"))?;
            }
        }
        Which::Software => {
            if on("networks") {
                for k in [r"Profiles", r"Signatures\Unmanaged", r"Signatures\Managed"] {
                    h.clear(&format!(r"Microsoft\Windows NT\CurrentVersion\NetworkList\{k}"))?;
                }
            }
            if on("passwords") {
                const LOGON: &str = r"Microsoft\Windows NT\CurrentVersion\Winlogon";
                h.delete_value(LOGON, "DefaultPassword")?;
                if h.string_of(LOGON, "AutoAdminLogon").as_deref() == Some("1") {
                    h.string(LOGON, "AutoAdminLogon", "0")?;
                }
            }
            if on("remote") {
                for k in ["TeamViewer", r"WOW6432Node\TeamViewer"] {
                    h.delete_value(k, "ClientID")?;
                }
                for (k, values) in [(r"TightVNC\Server", &["Password", "PasswordViewOnly", "ControlPassword"][..]), (r"RealVNC\vncserver", &["Password"]), (r"TigerVNC\WinVNC4", &["Password"]), (r"ORL\WinVNC3\Default", &["Password"])] {
                    values.iter().try_for_each(|v| h.delete_value(k, v))?;
                }
            }
        }
        Which::User => {
            if on("history") {
                delete(r"Software\Microsoft\Windows\CurrentVersion\Explorer", &[
                    "RunMRU", "TypedPaths", "RecentDocs", "WordWheelQuery", r"ComDlg32\OpenSavePidlMRU", r"ComDlg32\LastVisitedPidlMRU", r"ComDlg32\CIDSizeMRU", "StreamMRU", "Map Network Drive MRU", "UserAssist", "FeatureUsage",
                ])?;
                delete(r"Software\Microsoft\Windows\CurrentVersion", &[r"Search\RecentApps", r"Applets\Paint\Recent File List", r"Applets\Wordpad\Recent File List"])?;
                h.delete_value(r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit", "LastKey")?;
                delete(&format!(r"Software\{SHELL}"), &["BagMRU", "Bags"])?;
                for v in h.children(r"Software\Microsoft\Office") {
                    for app in ["Word", "Excel", "PowerPoint", "Access", "Publisher", "Visio"] {
                        delete(&format!(r"Software\Microsoft\Office\{v}\{app}"), &["File MRU", "Place MRU", "User MRU", "Reading Locations"])?;
                    }
                }
            }
            if on("passwords") {
                for v in h.children(r"Software\Microsoft\Office") {
                    h.delete(&format!(r"Software\Microsoft\Office\{v}\Common\Identity"))?;
                }
                h.delete(r"Software\OpenSSH\Agent\Keys")?;
            }
            if on("remote") {
                delete(r"Software\Microsoft\Terminal Server Client", &["Default", "Servers"])?;
                delete("Software", &[r"SimonTatham\PuTTY\Sessions", r"SimonTatham\PuTTY\SshHostKeys", r"Martin Prikryl\WinSCP 2\Sessions", r"Martin Prikryl\WinSCP 2\SshHostKeys", r"RealVNC\vncviewer", r"TightVNC\Viewer"])?;
            }
        }
        Which::Classes => delete(&format!(r"Local Settings\Software\{SHELL}"), &["BagMRU", "Bags", "MuiCache"])?,
    }
    Ok(())
}

/// A copy that asks nobody's leave: these files are for the system and one person only.
fn copy(from: &Path, to: &Path) -> Res<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const AS_A_BACKUP: u32 = 0x0200_0000;
    let mut f = std::fs::OpenOptions::new().read(true).custom_flags(AS_A_BACKUP).open(from).map_err(|e| io("file_read")(e).with(from.display()))?;
    std::fs::File::create(to).and_then(|mut t| std::io::copy(&mut f, &mut t)).map(|_| ()).map_err(|e| io("work_dir")(e).with(from.display()))
}

/// Clean copies of the registry files: (path in the image, the copy). `root`: the Windows that is saved, `dir`: an
/// empty folder.
pub fn clean_copies(root: &Path, kinds: &[String], people: &[String], dir: &Path, run: &Run) -> Res<Vec<(String, PathBuf)>> {
    crate::hive::privileges();
    let on = |k: &str| kinds.iter().any(|x| x == k);
    let mut all = Vec::new();
    let list = registry(kinds, people);
    for (n, (which, at)) in list.iter().enumerate() {
        run.check()?;
        let from = root.join(&at[1..]);
        if from.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            continue;
        }
        let here = dir.join(n.to_string());
        std::fs::create_dir_all(&here).map_err(io("work_dir"))?;
        let file = here.join("kayit");
        copy(&from, &file)?;
        // (in a snapshot the last changes may still be in the logs; they are read with it)
        for log in [".LOG1", ".LOG2"] {
            let from = PathBuf::from(format!("{}{log}", from.display()));
            if from.symlink_metadata().is_ok() {
                copy(&from, &PathBuf::from(format!("{}{log}", file.display())))?;
            }
        }
        let h = Hive::load(&file, &run.undo)?;
        let done = clean(*which, &h, &on).and_then(|()| h.save(&here.join("temiz")));
        h.close(&run.undo)?;
        done?;
        run.line(format!("    {at}"));
        all.push((at.clone(), here.join("temiz")));
        run.part(n as u64 + 1, list.len() as u64);
    }
    Ok(all)
}

/// Puts them into the image shown as a folder, with the rights the old ones had.
pub fn put_in(root: &Path, image: &Path, files: &[(String, PathBuf)]) -> Res<()> {
    crate::hive::privileges();
    for (at, clean) in files {
        let to = image.join(&at[1..]);
        std::fs::copy(clean, &to).map_err(|e| io("disk_write")(e).with(at))?;
        crate::safe::as_like(&root.join(&at[1..]), &to)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(k: &[&str]) -> Vec<String> {
        k.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_backup_keeps_everything_but_what_windows_makes_anew() {
        let x = exclude(&[], &["Ada".into()]);
        assert!(x.has(r"\pagefile.sys") && x.has(r"\System Volume Information\x") && x.has(r"\$Recycle.Bin\S-1\a"));
        for kept in [r"\Users\Ada\.ssh\id_ed25519", r"\Users\Ada\Documents\a.docx", r"\ProgramData\Microsoft\Wlansvc\Profiles\Interfaces\x", r"\Windows\System32\config\SYSTEM"] {
            assert!(!x.has(kept), "{kept}");
        }
    }

    #[test]
    fn every_kind_does_something_and_nothing_is_said_twice() {
        for k in ALL {
            assert!(!of_a_user(k).is_empty() || !of_the_computer(k).is_empty() || in_registry(&kinds(&[k])), "{k}");
            assert_eq!(in_registry(&kinds(&[k])), !registry(&kinds(&[k]), &["Ada".into()]).is_empty(), "{k}");
        }
        for list in ALL.iter().flat_map(|k| [of_a_user(k), of_the_computer(k)]) {
            assert!(list.iter().all(|r| r.starts_with('\\')), "{list:?}");
        }
    }

    #[test]
    fn passwords_and_sessions_stay_out_when_asked() {
        let x = exclude(&kinds(&ALL), &["Ada Ş".into(), "çocuk".into()]);
        for out in [
            r"\Users\Ada Ş\AppData\Local\Google\Chrome\User Data\Default\Login Data",
            r"\Users\çocuk\AppData\Roaming\Mozilla\Firefox\Profiles\x\logins.json",
            r"\Users\Ada Ş\.ssh\id_ed25519",
            r"\Users\Ada Ş\AppData\Local\Packages\5319275A.WhatsAppDesktop_cv1g1gvanyjgm\LocalState\x",
            r"\Users\Ada Ş\AppData\Local\Packages\Claude_pzs8sxrjxfjjc\x",
            r"\Users\Ada Ş\OneDrive - Okul\x.docx",
            r"\Users\Ada Ş\Desktop\x.txt",
            r"\ProgramData\AnyDesk\service.conf",
            r"\Users\Ada Ş\NTUSER.DAT",
            r"\Users\Ada Ş\NTUSER.DAT{53b39e88-18c4-11ea-a811-000d3aa4692b}.TM.blf",
            r"\Users\Ada Ş\ntuser.dat.LOG1",
            r"\Windows\System32\config\SOFTWARE",
            r"\Users\Ada Ş\AppData\Local\Packages\Microsoft.WindowsNotepad_8wekyb3d8bbwe\LocalState\TabState\x.bin",
            r"\ProgramData\Microsoft\Search\Data\Applications\Windows\Windows.db",
            r"\Users\Public\Documents\x.txt",
        ] {
            assert!(x.has(out), "{out}");
        }
        // the folders themselves, the programs and their settings stay
        for kept in [r"\Users\Ada Ş\Desktop", r"\Users\Ada Ş\Documents", r"\Users\Ada Ş\AppData\Local\Programs\x.exe", r"\Program Files\Google\Chrome\Application\chrome.exe", r"\Users\Ada Ş\ntuser.ini", r"\Windows\System32\config\SAM", r"\Windows\System32\config\SYSTEMX", r"\Users\Ada Ş\AppData\Local\Packages\Microsoft.WindowsNotepad_8wekyb3d8bbwe\Settings\settings.dat"] {
            assert!(!x.has(kept), "{kept}");
        }
        // nothing personal is left out, then the registry goes in as it is
        assert!(!exclude(&kinds(&["temp", "logs"]), &["Ada".into()]).has(r"\Users\Ada\NTUSER.DAT"));
    }

    #[test]
    fn projects_and_notes_right_under_a_person_are_personal_too() {
        let root = std::env::temp_dir().join(format!("wm_people_{}", std::process::id()));
        for d in [r"Ada\AppData\Local", r"Ada\Desktop", r"Ada\Projects\x", r"Ada\.vscode", r"Ada\scoop", r"Ada.old\Belgeler", "Public", "Default"] {
            std::fs::create_dir_all(root.join("Users").join(d)).unwrap();
        }
        for f in [r"Ada\NTUSER.DAT", r"Ada\ntuser.ini", r"Ada\notlar.txt", r"Ada\.bash_history"] {
            std::fs::write(root.join("Users").join(f), "x").unwrap();
        }
        let p = people(&root).unwrap();
        assert_eq!(p, ["Ada", "Ada.old"]);
        assert_eq!(accounts(&root), ["Ada"]);
        assert_eq!(loose(&root, &p), [r"\Users\Ada.old\Belgeler", r"\Users\Ada\Projects", r"\Users\Ada\notlar.txt"]);
        assert_eq!(loose(&root, &["Yok".into()]), [r"\Users\Yok"]);
        let x = exclude(&kinds(&["files", "history"]), &p).and(loose(&root, &p));
        assert!(x.has(r"\Users\Ada\Projects\x\a.rs") && x.has(r"\Users\Ada\NOTLAR.txt") && x.has(r"\Users\Ada\.bash_history") && !x.has(r"\Users\Ada\.vscode\a") && !x.has(r"\Users\Ada\ntuser.ini"));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// On this computer the list of people comes from their folders.
    #[test]
    fn people_are_found() {
        let me = std::env::var("USERPROFILE").unwrap();
        let me = me.rsplit('\\').next().unwrap().to_string();
        assert!(people(Path::new("C:\\")).unwrap().contains(&me));
        assert!(!other_folders(Path::new("C:\\")).iter().any(|n| n == "Windows" || n == "Users"));
    }
}
