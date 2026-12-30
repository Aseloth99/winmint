//! "Temiz Kurulum": Microsoft's own install ISO with the answers already in it. Its Windows image stays closed, so
//! nothing personal can get in, and it may be given to anybody. The disk is always chosen by the person who installs:
//! there is no answer about it.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fail::{Fail, Res, io};
use crate::job::{Run, Step, step};
use crate::lang::{bytes, t};
use crate::undo::{PART, Undo};
use crate::wim::Wim;
use crate::{backup, iso, machine, points, tf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    /// The ISO as Microsoft gives it.
    pub iso: PathBuf,
    pub folder: PathBuf,
    pub file: String,
    /// "tr-TR": dates, numbers, the keyboard.
    pub region: String,
    /// "Turkey Standard Time"
    pub time_zone: String,
    /// A local account without a password (one in the file could be read by everybody). None: Windows asks.
    pub account: Option<String>,
    pub computer: Option<String>,
    /// Lets Windows 11 onto a computer Microsoft does not list (no TPM 2.0, an older processor).
    pub old_computer: bool,
    /// No advertising id, no suggestions, the least diagnostic data.
    pub privacy: bool,
    /// Windows does not encrypt the disk by itself.
    pub no_encryption: bool,
    /// Apps that come with Windows and are taken out (`APPS`).
    pub without: Vec<String>,
    /// winget ids that are installed at the first sign-in.
    pub programs: Vec<String>,
    /// Folders with drivers (.inf).
    pub drivers: Vec<PathBuf>,
    pub check: bool,
}

/// The apps that can be left out, by the name of their package. What Windows needs itself (Store, App Installer,
/// Security, Photos, Notepad, Calculator …) is not here.
pub const APPS: &[&str] = &[
    "Clipchamp.Clipchamp", "Microsoft.549981C3F5F10", "Microsoft.BingNews", "Microsoft.BingSearch", "Microsoft.BingWeather", "Microsoft.Copilot", "Microsoft.GamingApp", "Microsoft.GetHelp", "Microsoft.Getstarted",
    "Microsoft.MicrosoftOfficeHub", "Microsoft.MicrosoftSolitaireCollection", "Microsoft.MicrosoftStickyNotes", "Microsoft.MixedReality.Portal", "Microsoft.OutlookForWindows", "Microsoft.People",
    "Microsoft.PowerAutomateDesktop", "Microsoft.SkypeApp", "Microsoft.Todos", "Microsoft.WindowsFeedbackHub", "Microsoft.WindowsMaps", "Microsoft.Xbox.TCUI", "Microsoft.XboxGamingOverlay",
    "Microsoft.XboxIdentityProvider", "Microsoft.XboxSpeechToTextOverlay", "Microsoft.YourPhone", "Microsoft.ZuneMusic", "Microsoft.ZuneVideo", "MicrosoftCorporationII.MicrosoftFamily",
    "MicrosoftCorporationII.QuickAssist", "MicrosoftTeams", "MSTeams", "microsoft.windowscommunicationsapps",
];

/// An account's name as Windows takes it.
pub fn good_account(name: &str) -> bool {
    const TAKEN: &[&str] = &["administrator", "guest", "defaultaccount", "defaultuser0", "system", "wdagutilityaccount", "none", "yönetici", "konuk", "local service", "network service"];
    (1..=20).contains(&name.chars().count())
        && name.trim() == name
        && !name.ends_with('.')
        && !name.chars().any(|c| c.is_control() || "\"/\\[]:;|=,+*?<>@%".contains(c))
        && !TAKEN.contains(&name.to_lowercase().as_str())
}

/// A winget id or a package name: goes into a script, so nothing else gets through.
fn good_id(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c)) && !id.starts_with('-')
}

fn good_region(r: &str) -> bool {
    (2..=12).contains(&r.len()) && r.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn component(name: &str, inside: &str) -> String {
    format!(
        "    <component name=\"{name}\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\r\n{inside}    </component>\r\n"
    )
}

fn commands(list: &[String]) -> String {
    let rows: String = list
        .iter()
        .enumerate()
        .map(|(i, c)| format!("        <RunSynchronousCommand wcm:action=\"add\"><Order>{}</Order><Path>{}</Path></RunSynchronousCommand>\r\n", i + 1, escape(c)))
        .collect();
    format!("      <RunSynchronous>\r\n{rows}      </RunSynchronous>\r\n")
}

fn locale(name: &str, a: &Ask, ui: &str) -> String {
    let setup = if name.ends_with("WinPE") { format!("      <SetupUILanguage><UILanguage>{ui}</UILanguage></SetupUILanguage>\r\n") } else { String::new() };
    component(name, &format!("{setup}      <InputLocale>{r}</InputLocale>\r\n      <SystemLocale>{r}</SystemLocale>\r\n      <UILanguage>{ui}</UILanguage>\r\n      <UserLocale>{r}</UserLocale>\r\n", r = escape(&a.region)))
}

const PREPARE: &str = "powershell.exe -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File C:\\WinMint\\hazirla.ps1";
const FIRST: &str = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\\WinMint\\programlar.ps1";

/// The answer file. `ui`: the language the ISO speaks.
pub fn answers(a: &Ask, ui: &str) -> String {
    let ui = escape(if good_region(ui) { ui } else { "en-US" });
    let mut x = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<!-- WinMint -->\r\n<unattend xmlns=\"urn:schemas-microsoft-com:unattend\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\r\n  <settings pass=\"windowsPE\">\r\n",
    );
    x += &locale("Microsoft-Windows-International-Core-WinPE", a, &ui);
    let mut setup = String::from("      <UserData><AcceptEula>true</AcceptEula></UserData>\r\n");
    if a.old_computer {
        let list: Vec<String> = ["BypassTPMCheck", "BypassSecureBootCheck", "BypassCPUCheck", "BypassRAMCheck", "BypassStorageCheck"]
            .iter()
            .map(|v| format!("reg.exe add HKLM\\SYSTEM\\Setup\\LabConfig /v {v} /t REG_DWORD /d 1 /f"))
            .collect();
        setup += &commands(&list);
    }
    x += &component("Microsoft-Windows-Setup", &setup);
    x += "  </settings>\r\n";
    if prepares(a) || a.account.is_some() || a.computer.is_some() {
        x += "  <settings pass=\"specialize\">\r\n";
        let mut list = Vec::new();
        if a.account.is_some() {
            list.push("reg.exe add HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\OOBE /v BypassNRO /t REG_DWORD /d 1 /f".to_string());
        }
        if prepares(a) {
            list.push(PREPARE.into());
        }
        if !list.is_empty() {
            x += &component("Microsoft-Windows-Deployment", &commands(&list));
        }
        if let Some(c) = &a.computer {
            x += &component("Microsoft-Windows-Shell-Setup", &format!("      <ComputerName>{}</ComputerName>\r\n", escape(c)));
        }
        x += "  </settings>\r\n";
    }
    x += "  <settings pass=\"oobeSystem\">\r\n";
    x += &locale("Microsoft-Windows-International-Core", a, &ui);
    let mut shell = format!("      <TimeZone>{}</TimeZone>\r\n      <OOBE>\r\n        <HideEULAPage>true</HideEULAPage>\r\n", escape(&a.time_zone));
    if a.account.is_some() {
        shell += "        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>\r\n";
    }
    if a.privacy {
        shell += "        <ProtectYourPC>3</ProtectYourPC>\r\n";
    }
    shell += "      </OOBE>\r\n";
    if let Some(n) = &a.account {
        let n = escape(n);
        shell += &format!(
            "      <UserAccounts><LocalAccounts><LocalAccount wcm:action=\"add\"><Name>{n}</Name><DisplayName>{n}</DisplayName><Group>Administrators</Group><Password><Value></Value><PlainText>true</PlainText></Password></LocalAccount></LocalAccounts></UserAccounts>\r\n"
        );
    }
    if !a.programs.is_empty() {
        shell += &format!("      <FirstLogonCommands><SynchronousCommand wcm:action=\"add\"><Order>1</Order><CommandLine>cmd.exe /c start \"WinMint\" {}</CommandLine></SynchronousCommand></FirstLogonCommands>\r\n", escape(FIRST));
    }
    x += &component("Microsoft-Windows-Shell-Setup", &shell);
    x + "  </settings>\r\n</unattend>\r\n"
}

fn prepares(a: &Ask) -> bool {
    a.privacy || a.no_encryption || !a.without.is_empty()
}

fn quoted_list(l: &[String]) -> String {
    l.iter().filter(|x| good_id(x)).map(|x| format!("'{x}'")).collect::<Vec<_>>().join(", ")
}

/// Runs once while Windows is being set up, before anybody has an account.
pub fn prepare_script(a: &Ask) -> String {
    let mut s = String::from("# WinMint: Windows kurulurken bir kez calisir / runs once while Windows is set up\r\n$ErrorActionPreference = 'Continue'\r\nStart-Transcript 'C:\\WinMint\\hazirla.txt' | Out-Null\r\n");
    s += "function Yaz($yol, $ad, $deger) { if (-not (Test-Path $yol)) { New-Item $yol -Force | Out-Null }; New-ItemProperty $yol -Name $ad -Value $deger -PropertyType DWord -Force | Out-Null }\r\n";
    if a.no_encryption {
        s += "Yaz 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\BitLocker' 'PreventDeviceEncryption' 1\r\n";
    }
    if a.privacy {
        s += "Yaz 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\CloudContent' 'DisableWindowsConsumerFeatures' 1\r\n\
              Yaz 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\AdvertisingInfo' 'DisabledByGroupPolicy' 1\r\n\
              Yaz 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection' 'AllowTelemetry' 1\r\n\
              Yaz 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\OOBE' 'DisablePrivacyExperience' 1\r\n\
              # her yeni hesabin baslangic ayarlari / what every new account starts with\r\n\
              reg.exe load 'HKU\\WinMint' 'C:\\Users\\Default\\NTUSER.DAT' | Out-Null\r\n\
              $k = 'Registry::HKEY_USERS\\WinMint\\Software\\Microsoft\\Windows\\CurrentVersion'\r\n\
              foreach ($ad in 'ContentDeliveryAllowed', 'SilentInstalledAppsEnabled', 'SystemPaneSuggestionsEnabled', 'SoftLandingEnabled', 'SubscribedContent-338388Enabled', 'SubscribedContent-338389Enabled', 'SubscribedContent-353694Enabled', 'SubscribedContent-353696Enabled') { Yaz \"$k\\ContentDeliveryManager\" $ad 0 }\r\n\
              Yaz \"$k\\AdvertisingInfo\" 'Enabled' 0\r\n\
              Yaz \"$k\\Privacy\" 'TailoredExperiencesWithDiagnosticDataEnabled' 0\r\n\
              Yaz 'Registry::HKEY_USERS\\WinMint\\Software\\Policies\\Microsoft\\Windows\\Explorer' 'DisableSearchBoxSuggestions' 1\r\n\
              [gc]::Collect(); [gc]::WaitForPendingFinalizers(); Start-Sleep 1\r\n\
              reg.exe unload 'HKU\\WinMint' | Out-Null\r\n";
    }
    if !a.without.is_empty() {
        s += &format!(
            "$gitsin = @({})\r\nGet-AppxProvisionedPackage -Online | Where-Object {{ $gitsin -contains $_.DisplayName }} | ForEach-Object {{ $_.DisplayName; Remove-AppxProvisionedPackage -Online -PackageName $_.PackageName | Out-Null }}\r\n",
            quoted_list(&a.without)
        );
    }
    // (with programs to install the folder is still needed, and goes after them; after an error the notes stay)
    let tidy = if a.programs.is_empty() { "if ($Error.Count -eq 0) { Remove-Item 'C:\\WinMint' -Recurse -Force -ErrorAction SilentlyContinue }\r\n" } else { "" };
    s + "Stop-Transcript | Out-Null\r\n" + tidy + "exit 0\r\n"
}

/// Runs in a window of its own at the first sign-in.
pub fn programs_script(a: &Ask) -> String {
    format!(
        "\u{feff}# WinMint: ilk oturumda bir kez çalışır / runs once at the first sign-in\r\n\
         $Host.UI.RawUI.WindowTitle = 'WinMint'\r\n\
         [Console]::OutputEncoding = [Text.Encoding]::UTF8\r\n\
         $programlar = @({list})\r\n\
         Write-Host ''; Write-Host '  {title}' -ForegroundColor Green; Write-Host '  {stay}'; Write-Host ''\r\n\
         # winget ilk oturumdan biraz sonra gelir, internet de öyle / winget and the network come a little later\r\n\
         for ($i = 0; $i -lt 90; $i++) {{\r\n\
         \x20   if (-not (Get-Command winget.exe -ErrorAction SilentlyContinue)) {{ Add-AppxPackage -RegisterByFamilyName -MainPackage 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe' -ErrorAction SilentlyContinue }}\r\n\
         \x20   if ((Get-Command winget.exe -ErrorAction SilentlyContinue) -and (Get-NetConnectionProfile -ErrorAction SilentlyContinue | Where-Object {{ $_.IPv4Connectivity -eq 'Internet' }})) {{ break }}\r\n\
         \x20   if ($i -eq 0) {{ Write-Host '  {wait}' -ForegroundColor Yellow }}\r\n\
         \x20   Start-Sleep 10\r\n\
         }}\r\n\
         $olmadi = @()\r\n\
         foreach ($p in $programlar) {{\r\n\
         \x20   Write-Host \"  $p\" -ForegroundColor Cyan\r\n\
         \x20   winget.exe install --id $p --exact --silent --source winget --accept-package-agreements --accept-source-agreements --disable-interactivity\r\n\
         \x20   if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne -1978335189) {{ $olmadi += $p }}\r\n\
         }}\r\n\
         Write-Host ''\r\n\
         if ($olmadi) {{ Write-Host ('  {failed} ' + ($olmadi -join ', ')) -ForegroundColor Yellow; Read-Host '  {enter}' }}\r\n\
         else {{ Write-Host '  {done}' -ForegroundColor Green; Start-Sleep 5; Remove-Item 'C:\\WinMint' -Recurse -Force -ErrorAction SilentlyContinue }}\r\n",
        list = quoted_list(&a.programs),
        title = t("Seçtiğin programlar kuruluyor", "Installing the programs you chose"),
        stay = t("Bu sırada bilgisayarı kullanabilirsin.", "You can use the computer meanwhile."),
        wait = t("İnternet bekleniyor: Wi-Fi ya da kabloyu bağla.", "Waiting for the internet: connect Wi-Fi or a cable."),
        failed = t("Kurulamayanlar:", "Not installed:"),
        enter = t("Kapatmak için Enter", "Press Enter to close"),
        done = t("Hepsi kuruldu.", "Everything is installed."),
    )
}

#[derive(Default)]
struct Work {
    target: PathBuf,
    dir: PathBuf,
    disc: Option<iso::Disc>,
    with: Vec<(String, PathBuf)>,
}

/// The working files are small and need no administrator: they lie with the user's own temporary files.
fn look(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let ok = good_region(&a.region) && !a.time_zone.is_empty() && a.time_zone.len() < 64 && a.programs.iter().all(|p| good_id(p)) && a.without.iter().all(|p| APPS.contains(&p.as_str()));
    if !ok {
        return Err(Fail::key("bad_request"));
    }
    if !backup::good_name(&a.file) || a.account.as_deref().is_some_and(|n| !good_account(n)) || a.computer.as_deref().is_some_and(|n| !crate::deploy::good_computer(n)) {
        return Err(Fail::key("name_bad"));
    }
    let size = a.iso.metadata().map_err(|e| io("iso_open")(e).with(a.iso.display()))?.len();
    let to = machine::drive(&backup::letter_of(&a.folder)?).ok_or(Fail::key("disk_gone"))?;
    if to.format.to_uppercase().starts_with("FAT") {
        return Err(Fail::key("disk_fat32").with(&to.letter));
    }
    crate::undo::sweep(&a.folder);
    if to.free < size + (256 << 20) {
        return Err(Fail::about("disk_full", tf!("{} {} boş", "{} {} free", to.letter, bytes(to.free))));
    }
    let disc = iso::Disc::open(&a.iso)?;
    if !disc.is_windows_setup() {
        return Err(Fail::key("iso_not_windows"));
    }
    if !disc.for_pcs() {
        return Err(Fail::key("iso_arm"));
    }
    w.disc = Some(disc);
    run.note(disc_says(w.disc.as_ref().map(|d| d.root())).0);
    Ok(())
}

/// What an ISO holds, for the page: (its Windows, its language).
pub fn look_into(iso: &Path) -> Res<(String, String)> {
    let disc = iso::Disc::open(iso)?;
    if !disc.is_windows_setup() {
        return Err(Fail::key("iso_not_windows"));
    }
    if !disc.for_pcs() {
        return Err(Fail::key("iso_arm"));
    }
    Ok(disc_says(Some(disc.root())))
}

/// (what the ISO holds, its language)
fn disc_says(root: Option<&Path>) -> (String, String) {
    let Some(root) = root else { return Default::default() };
    let wim = ["install.wim", "install.esd"].iter().map(|f| root.join("sources").join(f)).find(|f| f.is_file());
    let found = wim.and_then(|f| Wim::open(&f, &std::env::temp_dir()).ok()).and_then(|w| w.xml().ok()).map(|x| points::read(&x)).unwrap_or_default();
    match found.first() {
        Some(p) => (if found.len() > 1 { tf!("{} ve {} sürüm daha", "{} and {} more editions", p.name, found.len() - 1) } else { p.name.clone() }, p.language.clone()),
        None => Default::default(),
    }
}

/// Every file under a folder, with its path from there.
fn files(root: &Path, at: &Path, all: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
    for e in std::fs::read_dir(at)? {
        let e = e?;
        let kind = e.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            files(root, &e.path(), all)?;
        } else if let Ok(rest) = e.path().strip_prefix(root) {
            all.push((rest.to_string_lossy().into_owned(), e.path()));
        }
    }
    Ok(())
}

fn fill(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let language = disc_says(w.disc.as_ref().map(|d| d.root())).1;
    w.dir = std::env::temp_dir().join(format!("WinMint-{}", std::process::id()));
    std::fs::create_dir_all(&w.dir).map_err(io("work_dir"))?;
    let mut put = |name: &str, at: &str, text: String| -> Res<()> {
        let f = w.dir.join(name);
        std::fs::write(&f, text).map_err(io("work_dir"))?;
        w.with.push((at.into(), f));
        Ok(())
    };
    put("autounattend.xml", "autounattend.xml", answers(a, &language))?;
    if prepares(a) {
        put("hazirla.ps1", r"sources\$OEM$\$1\WinMint\hazirla.ps1", prepare_script(a))?;
    }
    if !a.programs.is_empty() {
        put("programlar.ps1", r"sources\$OEM$\$1\WinMint\programlar.ps1", programs_script(a))?;
    }
    let mut count = 0;
    for (i, d) in a.drivers.iter().enumerate() {
        let mut found = Vec::new();
        files(d, d, &mut found).map_err(|e| io("file_read")(e).with(d.display()))?;
        if !found.iter().any(|f| f.0.to_lowercase().ends_with(".inf")) {
            return Err(Fail::key("no_drivers").with(d.display()));
        }
        count += found.iter().filter(|f| f.0.to_lowercase().ends_with(".inf")).count();
        w.with.extend(found.into_iter().map(|(at, f)| (format!(r"$WinPEDriver$\{}\{at}", i + 1), f)));
    }
    if count > 0 {
        run.note(tf!("{} sürücü", "{} drivers", count));
    }
    Ok(())
}

fn write(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let disc = w.disc.take().ok_or(Fail::key("bad_request"))?;
    std::fs::create_dir_all(&a.folder).map_err(|e| io("disk_write")(e).with(a.folder.display()))?;
    w.target = backup::free_name(&a.folder, &a.file, "iso");
    let part = PathBuf::from(format!("{}{PART}", w.target.display()));
    let later = run.undo.later(Undo::File { path: part.clone() })?;
    let _com = iso::Com::start();
    let label = Some(disc.label()).filter(|l| !l.is_empty()).unwrap_or_else(|| "WINMINT".into());
    let share = if a.check { 60.0 } else { 100.0 };
    let sum = iso::write(&iso::Parts { ground: disc.root(), without: vec![], with: std::mem::take(&mut w.with), label }, &part, &|done, all| {
        run.percent(share * done as f64 / all.max(1) as f64);
        !run.control.stopped()
    })?;
    if a.check {
        backup::onto_the_disk(&part)?;
    }
    if a.check && backup::sum_of(&part, &|d| run.percent(share + (100.0 - share) * d), run)? != sum {
        return Err(Fail::key("copy_broken"));
    }
    backup::finish(&part, &w.target)?;
    run.undo.forget(later)?;
    run.note(format!("{} · {}", w.target.file_name().unwrap_or_default().to_string_lossy(), bytes(w.target.metadata().map(|m| m.len()).unwrap_or(0))));
    run.made(&w.target);
    Ok(())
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

impl Drop for Work {
    fn drop(&mut self) {
        if !self.dir.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

pub fn steps() -> Vec<Step<State>> {
    vec![
        step(t("ISO inceleniyor", "Looking at the ISO"), 3.0, |s: &mut State, r| look(&s.ask, &mut s.work, r)),
        step(t("Yanıtlar hazırlanıyor", "Preparing the answers"), 2.0, |s: &mut State, r| fill(&s.ask, &mut s.work, r)),
        step(t("ISO yazılıyor", "Writing the ISO"), 95.0, |s: &mut State, r| write(&s.ask, &mut s.work, r)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask() -> Ask {
        Ask {
            iso: r"D:\Win11.iso".into(), folder: r"D:\".into(), file: "WinMint".into(), region: "tr-TR".into(), time_zone: "Turkey Standard Time".into(), account: Some("Ada & Can".into()),
            computer: Some("ADA-PC".into()), old_computer: true, privacy: true, no_encryption: true, without: vec!["Microsoft.BingNews".into(), "MSTeams".into()],
            programs: vec!["7zip.7zip".into(), "Notepad++.Notepad++".into()], drivers: vec![], check: true,
        }
    }

    /// Windows' own readers take what is written: XML and both scripts.
    #[test]
    fn windows_can_read_the_answers() {
        let dir = std::env::temp_dir().join(format!("wm-clean-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let least = Ask { account: None, computer: None, old_computer: false, privacy: false, no_encryption: false, without: vec![], programs: vec![], ..ask() };
        std::fs::write(dir.join("a.xml"), answers(&ask(), "tr-TR")).unwrap();
        std::fs::write(dir.join("b.xml"), answers(&least, "")).unwrap();
        std::fs::write(dir.join("a.ps1"), prepare_script(&ask())).unwrap();
        std::fs::write(dir.join("b.ps1"), programs_script(&ask())).unwrap();
        let (run, _h) = crate::job::tests::a_run();
        let said = crate::tools::powershell(
            &run,
            &format!(
                "$d={}; foreach($n in 'a','b'){{ $x=New-Object Xml.XmlDocument; $x.Load(\"$d\\$n.xml\"); $m=New-Object Xml.XmlNamespaceManager $x.NameTable; $m.AddNamespace('u','urn:schemas-microsoft-com:unattend'); \
                 \"$n $($x.SelectNodes('//u:component',$m).Count) $($x.SelectSingleNode('//u:LocalAccount/u:Name',$m).InnerText) $($x.SelectNodes('//u:RunSynchronousCommand',$m).Count)\"; \
                 $e=$null; [void][Management.Automation.Language.Parser]::ParseFile(\"$d\\$n.ps1\",[ref]$null,[ref]$e); \"hata $($e.Count)\" }}",
                crate::tools::quoted(&dir.display().to_string())
            ),
        )
        .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(said.lines().collect::<Vec<_>>(), ["a 6 Ada & Can 7", "hata 0", "b 4  0", "hata 0"], "{said}");
    }

    #[test]
    fn the_disk_is_never_answered_and_no_password_is_written() {
        let x = answers(&ask(), "tr-TR");
        assert!(!x.contains("DiskConfiguration") && !x.contains("WillWipeDisk") && !x.contains("InstallTo"));
        assert!(x.contains("<Value></Value>"));
        assert!(!x.contains("ProductKey"));
    }

    #[test]
    fn only_harmless_names_get_into_the_scripts() {
        for bad in ["", "a b", "x';calc;'", "a$b", "-x", "a\nb"] {
            assert!(!good_id(bad), "{bad}");
        }
        assert!(APPS.iter().all(|a| good_id(a)));
        for bad in ["", "Administrator", "a/b", "a%b", " a", "a.", "Ada\"", "abcdefghijklmnopqrstu"] {
            assert!(!good_account(bad), "{bad}");
        }
        assert!(good_account("Çağrı Gümüş") && good_account("ada"));
    }

    /// A whole ISO out of a small stand-in for Microsoft's.
    #[test]
    fn an_iso_with_answers_and_drivers() {
        let dir = std::env::temp_dir().join(format!("wm-clean2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ground = dir.join("ms");
        crate::start::lay_out(&ground).unwrap();
        std::fs::create_dir_all(ground.join("sources")).unwrap();
        std::fs::write(ground.join(r"sources\boot.wim"), b"boot").unwrap();
        std::fs::write(ground.join("setup.exe"), b"setup").unwrap();
        std::fs::create_dir_all(dir.join(r"surucu\ağ")).unwrap();
        std::fs::write(dir.join(r"surucu\ağ\kart.inf"), b"[Version]").unwrap();
        let com = iso::Com::start();
        iso::write(&iso::Parts { ground: &ground, without: vec![], with: vec![], label: "CCCOMA_X64".into() }, &dir.join("ms.iso"), &|_, _| true).unwrap();
        drop(com);
        let a = Ask { iso: dir.join("ms.iso"), folder: dir.clone(), drivers: vec![dir.join("surucu")], ..ask() };
        let (run, h) = crate::job::tests::a_run();
        let how = crate::job::execute("temiz", steps(), &mut State::new(a), &run);
        assert_eq!(how, crate::job::Ended::Done, "{:?}", h.0.lock().unwrap());
        let d = iso::Disc::open(&dir.join("WinMint.iso")).unwrap();
        assert_eq!(d.label(), "CCCOMA_X64");
        assert_eq!(iso::name_of(&dir.join("ms.iso")).as_deref(), Some("CCCOMA_X64"));
        assert!(crate::points::discs_in(&dir).is_empty(), "a disc of somebody else");
        assert!(d.is_windows_setup());
        assert!(std::fs::read_to_string(d.root().join("autounattend.xml")).unwrap().contains("Ada &amp; Can"));
        assert_eq!(std::fs::read(d.root().join(r"$WinPEDriver$\1\ağ\kart.inf")).unwrap(), b"[Version]");
        assert!(d.root().join(r"sources\$OEM$\$1\WinMint\programlar.ps1").is_file());
        assert_eq!(std::fs::read(d.root().join("setup.exe")).unwrap(), b"setup");
        drop(d);
        assert!(!std::env::temp_dir().join(format!("WinMint-{}", std::process::id())).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
