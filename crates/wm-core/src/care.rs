//! Looking after a Windows: repairs, drivers, updates, tools. Every one is a job of its own, done with Windows' own tools.
//! Turning Defender off is not here on purpose: Windows Security has a switch for that, and a program that carries one
//! is taken for malware itself.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::disks::{self, Kind};
use crate::fail::{Fail, Res, io};
use crate::job::{Run, Step, step};
use crate::lang::{bytes, t};
use crate::tools::{self, Says};
use crate::undo::Undo;
use crate::{backup, machine, safe, tf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Care {
    /// `windows`: "C:" (another Windows than the running one is repaired from outside).
    Files { windows: String },
    Disk { windows: String },
    BootLook { windows: String },
    Boot { windows: String },
    Recovery,
    Network,
    RestorePoint,
    CleanOld,
    UpdateReset,
    /// 0 = go on again.
    UpdatePause { days: u32 },
    Programs,
    Store,
    DriversSave { folder: PathBuf },
    DriversAdd { folder: PathBuf },
    DefenderOn,
    Scan { folder: PathBuf },
    FastStart { on: bool },
    Battery { file: PathBuf },
}

impl Care {
    pub fn title(&self) -> &'static str {
        match self {
            Care::Files { .. } => t("Sistem dosyalarını onar", "Repair system files"),
            Care::Disk { .. } => t("Diski denetle", "Check the disk"),
            Care::BootLook { .. } => t("Başlatma dosyalarını denetle", "Check the boot files"),
            Care::Boot { .. } => t("Başlatmayı onar", "Repair the boot files"),
            Care::Recovery => t("Kurtarma ortamını aç", "Turn on the recovery environment"),
            Care::Network => t("Ağı sıfırla", "Reset the network"),
            Care::RestorePoint => t("Geri yükleme noktası oluştur", "Make a restore point"),
            Care::CleanOld => t("Eski güncelleme dosyalarını temizle", "Clean up old update files"),
            Care::UpdateReset => t("Windows Update'i sıfırla", "Reset Windows Update"),
            Care::UpdatePause { days: 0 } => t("Güncellemeleri sürdür", "Go on with updates"),
            Care::UpdatePause { .. } => t("Güncellemeleri duraklat", "Pause updates"),
            Care::Programs => t("Programları güncelle", "Update programs"),
            Care::Store => t("Mağaza uygulamalarını güncelle", "Update Store apps"),
            Care::DriversSave { .. } => t("Sürücüleri yedekle", "Save the drivers"),
            Care::DriversAdd { .. } => t("Sürücüleri yükle", "Install drivers"),
            Care::DefenderOn => t("Defender'ı aç", "Turn Defender on"),
            Care::Scan { .. } => t("Klasörü tara", "Scan a folder"),
            Care::FastStart { on: true } => t("Hızlı Başlatma'yı aç", "Turn on Fast Startup"),
            Care::FastStart { on: false } => t("Hızlı Başlatma'yı kapat", "Turn off Fast Startup"),
            Care::Battery { .. } => t("Pil raporu", "Battery report"),
        }
    }

    /// Can the window do it itself?
    pub fn needs_admin(&self) -> bool {
        !matches!(self, Care::Battery { .. } | Care::Scan { .. })
    }
}

fn is_live(windows: &str) -> bool {
    windows.eq_ignore_ascii_case(&machine::system_drive())
}

/// "D:", with a Windows on it.
fn a_windows(windows: &str) -> Res<()> {
    let ok = windows.len() == 2 && windows.as_bytes()[0].is_ascii_alphabetic() && windows.ends_with(':');
    if ok && machine::drive(windows).is_some_and(|d| d.windows) { Ok(()) } else { Err(Fail::key("not_found").with(windows)) }
}

/// The part before the last word of a job: done, or worth reading.
fn judge(r: &Run, good: bool, yes: &str, no: &str) {
    if good { r.note(yes) } else { r.warn(no) }
}

fn system_files(w: &str, r: &Run) -> Res<()> {
    let mut args = vec!["/scannow".to_string()];
    if !is_live(w) {
        args.extend([format!("/offbootdir={w}\\"), format!("/offwindir={w}\\Windows")]);
    }
    let code = tools::run(r, "sfc.exe", &args.iter().map(String::as_str).collect::<Vec<_>>(), Says::Utf16, &mut |l| r.line(format!("    {l}")))?;
    judge(r, code == 0, t("Sistem dosyaları sağlam", "System files are sound"), t("Bazı dosyalar onarılamadı. Yeniden başlatıp tekrar deneyin.", "Some files could not be repaired. Restart and try again."));
    Ok(())
}

fn store(w: &str, r: &Run) -> Res<()> {
    let target = if is_live(w) { "/Online".to_string() } else { format!("/Image:{w}\\") };
    tools::dism(r, &[&target, "/Cleanup-Image", "/RestoreHealth"])
}

fn check_disk(w: &str, r: &Run) -> Res<()> {
    let args: Vec<&str> = if is_live(w) { vec![w, "/scan"] } else { vec![w] };
    match tools::told(r, "chkdsk.exe", &args)? {
        // (2: some tidying could be done, which a look alone does not do)
        0 | 2 => r.note(t("Diskte hata yok", "No errors on the disk")),
        1 => r.note(t("Bulunan hatalar düzeltildi", "The errors that were found are repaired")),
        c => r.warn(tf!("Düzeltilemeyen hatalar var (kod {}). Yeniden başlatıp tekrar deneyin; sürerse disk arızalı olabilir.", "Some errors could not be repaired (code {}). Restart and try again; if they stay, the disk may be failing.", c)),
    }
    Ok(())
}

/// The boot partition of a Windows: (disk, partition).
fn boot_partition(w: &str) -> Res<(u32, u32)> {
    let disk = disks::home(Path::new(&format!("{w}\\"))).first().ok_or(Fail::key("boot_missing"))?;
    let d = disks::list().into_iter().find(|d| d.number == disk).ok_or(Fail::key("boot_missing"))?;
    let p = d.parts.iter().find(|p| p.kind == Kind::Boot).ok_or(Fail::key("boot_missing"))?;
    Ok((disk, p.number))
}

const BOOT_FILES: [&str; 3] = [r"EFI\Microsoft\Boot\BCD", r"EFI\Microsoft\Boot\bootmgfw.efi", r"EFI\Boot\bootx64.efi"];

fn boot_look(w: &str, r: &Run) -> Res<()> {
    let (disk, part) = boot_partition(w)?;
    let root = disks::inside(disk, part);
    // (the running system holds the first one open: its folder knows it)
    let missing: Vec<&str> = BOOT_FILES.into_iter().filter(|f| root.join(f).symlink_metadata().is_err()).collect();
    if missing.is_empty() {
        r.note(t("Başlatma dosyaları tam", "All boot files are there"));
    } else {
        r.warn(tf!("Eksik: {}. Başlatmayı onarın.", "Missing: {}. Repair the boot files.", missing.join(", ")));
    }
    Ok(())
}

fn write_boot(r: &Run, windows: &str, to: &[&str]) -> Res<u32> {
    crate::deploy::write_boot(r, &["bcdboot.exe".to_string()], Path::new(windows), to, crate::deploy::uefi())
}

fn boot_repair(w: &str, r: &Run) -> Res<()> {
    let windows = format!("{w}\\Windows");
    let old = safe::own_folder()?.join(format!("BCD-{}", backup::now().replace(':', "")));
    let done = if is_live(w) {
        if tools::told(r, "bcdedit.exe", &["/export", &old.display().to_string()])? == 0 {
            r.line(tf!("    Eski kayıt saklandı: {}", "    The old entry is kept: {}", old.display()));
        }
        // (without a word about the firmware: that one is taken only together with a partition, "invalid parameter" else)
        write_boot(r, &windows, &[])?
    } else {
        // (another disk's boot partition has no letter: it gets one for the moment)
        let (disk, part) = boot_partition(w)?;
        let letter = crate::deploy::free_letter().ok_or(Fail::key("boot_missing"))?;
        let dir = PathBuf::from(format!("{}\\{}", machine::system_drive(), crate::undo::WORK));
        r.undo.later(Undo::WorkDir { path: dir.clone() })?;
        safe::work_folder(&dir)?;
        let on = disks::list().into_iter().find(|d| d.number == disk).ok_or(Fail::key("boot_missing"))?;
        r.undo.later(Undo::Letter { letter, disk: disks::make_of(&on.mark).into() })?;
        let script = dir.join("harf.txt");
        std::fs::write(&script, format!("select disk {disk}\r\nselect partition {part}\r\nassign letter={letter}\r\nexit\r\n")).map_err(io("work_dir"))?;
        if tools::told(r, "diskpart.exe", &["/s", &script.display().to_string()])? != 0 {
            return Err(Fail::key("boot_missing"));
        }
        let bcd = format!(r"{letter}:\EFI\Microsoft\Boot\BCD");
        let _ = tools::told(r, "bcdedit.exe", &["/store", &bcd, "/export", &old.display().to_string()])?;
        write_boot(r, &windows, &["/s", &format!("{letter}:"), "/f", "UEFI"])?
    };
    if done != 0 {
        return Err(Fail::code("boot_write", done));
    }
    r.note(t("Başlatma kaydı yenilendi", "The boot entry is new"));
    Ok(())
}

fn recovery_on(r: &Run) -> Res<()> {
    if tools::told(r, "reagentc.exe", &["/enable"])? != 0 {
        return Err(Fail::key("recovery_missing"));
    }
    r.note(t("Kurtarma ortamı açık", "The recovery environment is on"));
    Ok(())
}

fn network(r: &Run) -> Res<()> {
    for (tool, args) in [("ipconfig.exe", &["/flushdns"][..]), ("netsh.exe", &["winsock", "reset"]), ("netsh.exe", &["int", "ip", "reset"])] {
        tools::told(r, tool, args)?;
    }
    r.note(t("Yeniden başlatınca geçerli olur", "It takes effect after a restart"));
    Ok(())
}

fn restore_point(r: &Run) -> Res<()> {
    // (a new Windows comes with it turned off)
    let off = machine::reg_dword(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore", "RPSessionInterval").unwrap_or(0) == 0;
    if off {
        tools::powershell(r, "Enable-ComputerRestore -Drive ([Environment]::GetFolderPath('Windows').Substring(0,3)) -ErrorAction Stop").map_err(|e| if e == Fail::Stopped { e } else { Fail::key("no_restore_point") })?;
        r.line(t("    Sistem Koruması kapalıydı, açıldı.", "    System Protection was off; it is on now."));
    }
    // (Windows makes one a day at most; that limit is lifted for a moment)
    tools::powershell(
        r,
        "$k='HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\SystemRestore';$n='SystemRestorePointCreationFrequency';$o=(Get-ItemProperty $k -ErrorAction SilentlyContinue).$n;\
         New-ItemProperty $k -Name $n -Value 0 -PropertyType DWord -Force|Out-Null;\
         try{Checkpoint-Computer -Description ('WinMint '+(Get-Date -f 'dd.MM.yyyy HH:mm')) -RestorePointType MODIFY_SETTINGS -WarningAction Stop}\
         finally{if($null -eq $o){Remove-ItemProperty $k -Name $n -ErrorAction SilentlyContinue}else{Set-ItemProperty $k -Name $n -Value $o}}",
    )
    .map_err(|e| if e == Fail::Stopped { e } else { Fail::key("no_restore_point") })?;
    r.note(t("Sorun olursa Sistem Geri Yükleme ile bu ana dönebilirsiniz", "If something goes wrong, System Restore brings you back to this moment"));
    Ok(())
}

fn clean_old(r: &Run) -> Res<()> {
    let free = || machine::drive(&machine::system_drive()).map_or(0, |d| d.free);
    let before = free();
    tools::dism(r, &["/Online", "/Cleanup-Image", "/StartComponentCleanup"])?;
    r.note(tf!("{} yer açıldı", "{} freed", bytes(free().saturating_sub(before))));
    Ok(())
}

fn update_reset(r: &Run) -> Res<()> {
    tools::powershell(
        r,
        "$s='usosvc','wuauserv','bits','dosvc';$s|%{Stop-Service $_ -Force -ErrorAction SilentlyContinue};\
         Remove-Item \"$([Environment]::GetFolderPath('Windows'))\\SoftwareDistribution\\Download\\*\" -Recurse -Force -ErrorAction SilentlyContinue;\
         'wuauserv','bits','dosvc','usosvc'|%{Start-Service $_ -ErrorAction SilentlyContinue}",
    )?;
    r.note(t("Yarım kalan indirmeler silindi, güncellemeleri yeniden denetleyin", "Unfinished downloads are gone; check for updates again"));
    Ok(())
}

/// Where Windows keeps its own pause (Settings, Windows Update).
const PAUSE: &str = "HKLM:\\SOFTWARE\\Microsoft\\WindowsUpdate\\UX\\Settings";

fn update_pause(days: u32, r: &Run) -> Res<()> {
    let days = days.min(365);
    let names = "'PauseFeatureUpdatesStartTime','PauseFeatureUpdatesEndTime','PauseQualityUpdatesStartTime','PauseQualityUpdatesEndTime','PauseUpdatesStartTime','PauseUpdatesExpiryTime'";
    let said = if days == 0 {
        tools::powershell(r, &format!("{names},'FlightSettingsMaxPauseDays'|%{{Remove-ItemProperty '{PAUSE}' -Name $_ -ErrorAction SilentlyContinue}}"))?;
        t("Güncellemeler normal şekilde gelir", "Updates come as usual").to_string()
    } else {
        let end = tools::powershell(
            r,
            &format!(
                "$f=\"yyyy-MM-dd'T'HH:mm:ss'Z'\";$a=(Get-Date).ToUniversalTime();$b=$a.AddDays({days});New-ItemProperty '{PAUSE}' -Name FlightSettingsMaxPauseDays -Value {days} -PropertyType DWord -Force|Out-Null;\
                 {names}|%{{$v=if($_ -match 'Start'){{$a}}else{{$b}};New-ItemProperty '{PAUSE}' -Name $_ -Value $v.ToString($f) -Force|Out-Null}};$b.ToLocalTime().ToString('dd.MM.yyyy')"
            ),
        )?;
        tf!("{} tarihine kadar duraklatıldı", "Paused until {}", end.trim())
    };
    r.note(said);
    Ok(())
}

/// What winget says: which programs it takes on. Its words differ by language; the brackets do not.
#[derive(Debug, Default, PartialEq)]
struct Winget {
    /// (name, id)
    seen: Vec<(String, String)>,
}

impl Winget {
    fn hear(&mut self, l: &str) {
        // "(1/3) Found 7-Zip [7zip.7zip] Version 26.00"
        if let Some((count, rest)) = l.strip_prefix('(').and_then(|r| r.split_once(") "))
            && count.split('/').all(|n| n.parse::<u32>().is_ok())
            && let Some((name, rest)) = rest.rsplit_once(" [")
            && let Some((id, _)) = rest.split_once(']')
        {
            let name = name.strip_prefix("Found ").or(name.strip_prefix("Bulundu ")).unwrap_or(name).trim();
            self.seen.push((name.into(), id.into()));
        }
    }

    /// Still in the list of those that could be newer? (A long id is cut off there, with an ellipsis.)
    fn still_old(id: &str, list: &[String]) -> bool {
        list.iter().flat_map(|l| l.split_whitespace()).any(|w| w == id || w.strip_suffix('…').is_some_and(|cut| cut.len() >= 6 && id.starts_with(cut)))
    }
}

/// winget, where the Store put it. The file people call it by lies in a folder of the user's own, where any program
/// could put another in its place, and ours would start that one with administrator rights: so it is only read, and what
/// is started is the program it leads to, in the folder only Windows writes to.
fn winget() -> Res<PathBuf> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::FSCTL_GET_REPARSE_POINT;
    const THE_LINK_ITSELF: u32 = 0x0020_0000;
    let no = || Fail::key("no_winget");
    let at = machine::known(&windows::Win32::UI::Shell::FOLDERID_LocalAppData).ok_or_else(no)?.join(r"Microsoft\WindowsApps\winget.exe");
    let file = std::fs::OpenOptions::new().read(true).custom_flags(THE_LINK_ITSELF).open(&at).map_err(|_| no())?;
    let mut b = vec![0u8; 16 << 10];
    let mut n = 0u32;
    // SAFETY: the file is open, the buffer's own length.
    unsafe { DeviceIoControl(HANDLE(file.as_raw_handle()), FSCTL_GET_REPARSE_POINT, None, 0, Some(b.as_mut_ptr() as *mut _), b.len() as u32, Some(&mut n), None) }.map_err(|_| no())?;
    b.truncate(n as usize);
    let store = machine::known(&windows::Win32::UI::Shell::FOLDERID_ProgramFiles).ok_or_else(no)?.join("WindowsApps");
    leads_to(&b, &store).filter(|p| p.is_file()).ok_or_else(no)
}

/// The content of such a link: its kind, the package, the program's name in it, and the file.
fn leads_to(link: &[u8], store: &Path) -> Option<PathBuf> {
    const APP_LINK: u32 = 0x8000_001B;
    const PACKAGE: &str = "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe";
    if link.len() < 12 || u32::from_le_bytes([link[0], link[1], link[2], link[3]]) != APP_LINK {
        return None;
    }
    let wide: Vec<u16> = link[12..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let parts: Vec<String> = wide.split(|&c| c == 0).map(String::from_utf16_lossy).collect();
    let [package, app, file, ..] = parts.as_slice() else { return None };
    let folder = file.strip_prefix(&format!("{}\\", store.display())).and_then(|f| f.strip_suffix(r"\winget.exe")).unwrap_or("");
    let good = package == PACKAGE && app == &format!("{PACKAGE}!winget") && folder.starts_with("Microsoft.DesktopAppInstaller_") && folder.ends_with("__8wekyb3d8bbwe") && !folder.contains(['\\', '/']);
    good.then(|| file.into())
}

fn programs(r: &Run) -> Res<()> {
    let winget = winget()?;
    let mut w = Winget::default();
    let args = ["upgrade", "--all", "--silent", "--source", "winget", "--accept-source-agreements", "--accept-package-agreements", "--disable-interactivity"];
    let code = tools::run_at(r, &winget, &args, Says::Utf8, &mut |l| {
        w.hear(l);
        r.line(format!("    {l}"));
    })?;
    if w.seen.is_empty() {
        return match code {
            0 | 0x8A15_002B => {
                r.note(t("Bütün programlar güncel", "Every program is up to date"));
                Ok(())
            }
            c => Err(Fail::code("tool_failed", c).with("winget")),
        };
    }
    // what became of them says the list, asked for once more
    let mut list = Vec::new();
    tools::run_at(r, &winget, &["upgrade", "--source", "winget", "--disable-interactivity"], Says::Utf8, &mut |l| list.push(l.to_string()))?;
    let (old, new): (Vec<_>, Vec<_>) = w.seen.iter().partition(|(_, id)| Winget::still_old(id, &list));
    let names = |l: &[&(String, String)]| l.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(", ");
    if old.is_empty() {
        r.note(tf!("{} program güncellendi: {}", "{} programs updated: {}", new.len(), names(&new)));
    } else {
        r.warn(tf!("Güncellenen: {}. Güncellenemeyen: {}", "Updated: {}. Not updated: {}", if new.is_empty() { "–".into() } else { names(&new) }, names(&old)));
    }
    Ok(())
}

fn store_apps(r: &Run) -> Res<()> {
    tools::powershell(r, "Get-CimInstance -Namespace root\\cimv2\\mdm\\dmmap -ClassName MDM_EnterpriseModernAppManagement_AppManagement01|Invoke-CimMethod -MethodName UpdateScanMethod|Out-Null")?;
    r.note(t("Mağaza arka planda indirip kuruyor", "The Store downloads and installs in the background"));
    Ok(())
}

/// "Lenovo_Yoga_7"
pub fn as_file_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let s = s.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_");
    if s.is_empty() { "PC".into() } else { s }
}

fn count_inf(dir: &Path) -> usize {
    let Ok(l) = std::fs::read_dir(dir) else { return 0 };
    l.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_symlink() => 0,
            Ok(t) if t.is_dir() => count_inf(&e.path()),
            _ => usize::from(e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("inf"))),
        })
        .sum()
}

fn drivers_save(folder: &Path, r: &Run) -> Res<()> {
    let to = folder.join(format!("{}_{}", as_file_name(&machine::model()), &backup::now()[..10]));
    std::fs::create_dir_all(&to).map_err(|e| io("disk_write")(e).with(to.display()))?;
    let code = tools::run(r, "pnputil.exe", &["/export-driver", "*", &to.display().to_string()], Says::Oem, &mut |l| r.line(format!("    {l}")))?;
    let n = count_inf(&to);
    if n == 0 {
        return Err(Fail::code("tool_failed", code).with("pnputil"));
    }
    r.made(&to);
    r.note(tf!("{} sürücü yedeklendi", "{} drivers saved", n));
    Ok(())
}

fn drivers_add(folder: &Path, r: &Run) -> Res<()> {
    if count_inf(folder) == 0 {
        return Err(Fail::key("no_drivers").with(folder.display()));
    }
    match tools::told(r, "pnputil.exe", &["/add-driver", &folder.join("*.inf").display().to_string(), "/subdirs", "/install"])? {
        0 => r.note(t("Sürücüler yüklendi", "The drivers are installed")),
        259 => r.note(t("Yeni sürücü gerekmedi, hepsi güncel", "Nothing new was needed")),
        3010 => r.warn(t("Yüklendi; bazıları için yeniden başlatmak gerekiyor", "Installed; some of them need a restart")),
        c => r.warn(tf!("Bazıları yüklenmedi (kod {}). Bu bilgisayara uymayan sürücüler varsa bu normaldir.", "Some were not installed (code {}). That is normal where they belong to another computer.", c)),
    }
    Ok(())
}

fn defender_on(r: &Run) -> Res<()> {
    // Only the policies that keep it off go; what Windows guards itself, it puts right at the next start.
    tools::powershell(
        r,
        "$p='HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows Defender';\
         'DisableAntiSpyware','DisableAntiVirus','PUAProtection','ServiceKeepAlive'|%{Remove-ItemProperty $p -Name $_ -ErrorAction SilentlyContinue};\
         Remove-Item \"$p\\Real-Time Protection\" -Recurse -Force -ErrorAction SilentlyContinue;\
         'DisableNotifications','DisableEnhancedNotifications'|%{Remove-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows Defender Security Center\\Notifications' -Name $_ -ErrorAction SilentlyContinue};\
         @{WinDefend=2;WdNisSvc=3;WdFilter=0;WdBoot=0;WdNisDrv=3;SecurityHealthService=3;wscsvc=2}.GetEnumerator()|%{\
         $k=\"HKLM:\\SYSTEM\\CurrentControlSet\\Services\\$($_.Key)\";if((Test-Path $k) -and (Get-ItemProperty $k).Start -eq 4){try{Set-ItemProperty $k -Name Start -Value $_.Value}catch{}}};\
         try{Start-Service WinDefend}catch{};try{Set-MpPreference -DisableRealtimeMonitoring $false}catch{}",
    )?;
    if !defends(machine::reg_dword) {
        r.warn(t("Windows açtırmadı. Windows Güvenliği'nden açmayı deneyin.", "Windows did not let it be turned on. Try it in Windows Security."));
    } else {
        r.note(t("Yeniden başlatınca Defender tam olarak çalışır", "Defender is fully back after a restart"));
    }
    Ok(())
}

fn scan(folder: &Path, r: &Run) -> Res<()> {
    let tool = machine::known(&windows::Win32::UI::Shell::FOLDERID_ProgramFiles).map(|d| d.join(r"Windows Defender\MpCmdRun.exe")).filter(|p| p.is_file()).ok_or(Fail::about("tool_missing", "MpCmdRun.exe"))?;
    let at = folder.display().to_string();
    let args = ["-Scan", "-ScanType", "3", "-File", at.trim_end_matches('\\'), "-DisableRemediation"];
    match tools::run_at(r, &tool, &args, Says::Oem, &mut |l| r.line(format!("    {l}")))? {
        0 => r.note(t("Tehdit bulunamadı", "No threats found")),
        2 => r.warn(t("TEHDİT BULUNDU. Ayrıntılar aşağıda ve Windows Güvenliği'nde.", "THREATS FOUND. See the details below and Windows Security.")),
        c => return Err(Fail::code("scan_failed", c)),
    }
    Ok(())
}

fn fast_start(on: bool, r: &Run) -> Res<()> {
    if on {
        tools::told(r, "powercfg.exe", &["/hibernate", "on"])?;
    }
    let v = if on { "1" } else { "0" };
    let code = tools::told(r, "reg.exe", &["add", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power", "/v", "HiberbootEnabled", "/t", "REG_DWORD", "/d", v, "/f"])?;
    if code == 0 { Ok(()) } else { Err(Fail::code("tool_failed", code).with("reg")) }
}

fn battery(file: &Path, r: &Run) -> Res<()> {
    let _ = std::fs::remove_file(file);
    let code = tools::told(r, "powercfg.exe", &["/batteryreport", "/output", &file.display().to_string()])?;
    if !file.is_file() {
        return Err(Fail::code("no_battery", code));
    }
    r.made(file);
    Ok(())
}

pub struct State(pub Care);

pub fn steps(c: &Care) -> Vec<Step<State>> {
    if let Care::Files { .. } = c {
        fn of(s: &State) -> Res<&str> {
            match &s.0 {
                Care::Files { windows } => a_windows(windows).map(|()| windows.as_str()),
                _ => Err(Fail::key("bad_request")),
            }
        }
        return vec![
            step(t("Windows bileşen deposu", "Windows' component store"), 50.0, |s: &mut State, r| store(of(s)?, r)).optional(),
            step(t("Sistem dosyaları", "System files"), 50.0, |s: &mut State, r| system_files(of(s)?, r)),
        ];
    }
    let one = step(c.title(), 1.0, |s: &mut State, r| match &s.0 {
        Care::Files { .. } => Err(Fail::key("bad_request")),
        Care::Disk { windows } => a_windows(windows).and_then(|()| check_disk(windows, r)),
        Care::BootLook { windows } => a_windows(windows).and_then(|()| boot_look(windows, r)),
        Care::Boot { windows } => a_windows(windows).and_then(|()| boot_repair(windows, r)),
        Care::Recovery => recovery_on(r),
        Care::Network => network(r),
        Care::RestorePoint => restore_point(r),
        Care::CleanOld => clean_old(r),
        Care::UpdateReset => update_reset(r),
        Care::UpdatePause { days } => update_pause(*days, r),
        Care::Programs => programs(r),
        Care::Store => store_apps(r),
        Care::DriversSave { folder } => drivers_save(folder, r),
        Care::DriversAdd { folder } => drivers_add(folder, r),
        Care::DefenderOn => defender_on(r),
        Care::Scan { folder } => scan(folder, r),
        Care::FastStart { on } => fast_start(*on, r),
        Care::Battery { file } => battery(file, r),
    });
    // (cut in the middle, these leave a service off or a boot entry half written)
    let short = matches!(c, Care::Boot { .. } | Care::Recovery | Care::Network | Care::RestorePoint | Care::UpdateReset | Care::UpdatePause { .. } | Care::DefenderOn | Care::FastStart { .. });
    vec![if short { one.whole() } else { one }]
}

/// What the pages show about this computer. Reading needs no administrator.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    /// "2027-01-15T10:00:00Z", while updates are paused.
    pub paused_until: Option<String>,
    /// A policy keeps Windows from updating by itself.
    pub updates_off: bool,
    pub defender: bool,
    pub tamper: bool,
    pub fast_start: bool,
    pub hibernate: bool,
    pub restart_pending: bool,
    pub battery: bool,
}

/// (it has a battery, it runs on it just now)
fn power() -> (bool, bool) {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut p = SYSTEM_POWER_STATUS::default();
    // SAFETY: a structure of ours.
    let has = unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.BatteryFlag & 128 == 0 && p.BatteryFlag != 255;
    (has, has && p.ACLineStatus == 0)
}

/// Whether a long job would eat the battery.
pub fn on_battery() -> bool {
    power().1
}

pub fn now() -> Now {
    let battery = power().0;
    let hibernate = machine::reg_dword(r"SYSTEM\CurrentControlSet\Control\Power", "HibernateEnabled") != Some(0);
    let end = machine::reg_text(r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings", "PauseUpdatesExpiryTime");
    Now {
        // (both are written the same way, so the later one is the greater text)
        paused_until: end.filter(|e| e.len() == 20 && e.as_str() > utc().as_str()),
        updates_off: machine::reg_dword(r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU", "NoAutoUpdate") == Some(1),
        defender: defends(machine::reg_dword),
        tamper: machine::reg_dword(r"SOFTWARE\Microsoft\Windows Defender\Features", "TamperProtection").is_some_and(|v| v & 1 == 1),
        fast_start: hibernate && machine::reg_dword(r"SYSTEM\CurrentControlSet\Control\Session Manager\Power", "HiberbootEnabled") == Some(1),
        hibernate,
        restart_pending: machine::restart_pending(),
        battery,
    }
}

/// Whether Defender protects this computer: its service may start, and neither a policy nor its own setting keeps it, or
/// its real-time protection, off. (A policy for the real-time protection alone leaves the service running: seen on a real
/// computer, where the page said "on".)
fn defends(number: impl Fn(&str, &str) -> Option<u32>) -> bool {
    const POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows Defender";
    const POLICY_LIVE: &str = r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection";
    const LIVE: &str = r"SOFTWARE\Microsoft\Windows Defender\Real-Time Protection";
    number(r"SYSTEM\CurrentControlSet\Services\WinDefend", "Start").is_some_and(|s| s != 4)
        && ![(POLICY, "DisableAntiSpyware"), (POLICY, "DisableAntiVirus"), (POLICY_LIVE, "DisableRealtimeMonitoring"), (LIVE, "DisableRealtimeMonitoring")]
            .iter()
            .any(|(key, name)| number(key, name) == Some(1))
}

fn utc() -> String {
    use windows::Win32::System::SystemInformation::GetSystemTime;
    // SAFETY: a plain call.
    let n = unsafe { GetSystemTime() };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", n.wYear, n.wMonth, n.wDay, n.wHour, n.wMinute, n.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defender_is_off_whichever_way_it_was_turned_off() {
        let start = (r"SYSTEM\CurrentControlSet\Services\WinDefend", "Start");
        let says = |set: &[(&str, &str, u32)]| defends(|k, n| set.iter().find(|s| (s.0, s.1) == (k, n)).map(|s| s.2));
        assert!(says(&[(start.0, start.1, 2)]) && !says(&[(start.0, start.1, 4)]) && !says(&[]), "the service");
        let policies = r"SOFTWARE\Policies\Microsoft\Windows Defender";
        for (key, name) in [
            (policies.to_string(), "DisableAntiSpyware"), (policies.to_string(), "DisableAntiVirus"),
            (format!(r"{policies}\Real-Time Protection"), "DisableRealtimeMonitoring"),
            (r"SOFTWARE\Microsoft\Windows Defender\Real-Time Protection".to_string(), "DisableRealtimeMonitoring"),
        ] {
            assert!(!says(&[(start.0, start.1, 2), (&key, name, 1)]), "{key} {name}");
            assert!(says(&[(start.0, start.1, 2), (&key, name, 0)]), "{key} {name}");
        }
    }

    #[test]
    fn winget_is_understood() {
        let mut w = Winget::default();
        for l in [
            "3 upgrades available.", "(1/3) Found 7-Zip [7zip.7zip] Version 26.00", "Downloading https://www.7-zip.org/a/7z2600-x64.exe", "Successfully installed",
            "(2/3) Found Mozilla Firefox (x64 tr) [Mozilla.Firefox] Version 150.0", "Installer failed with exit code: 1603", "(3/3) Found Git [Git.Git] Version 2.60", "Successfully installed",
        ] {
            w.hear(l);
        }
        let ids: Vec<&str> = w.seen.iter().map(|p| p.1.as_str()).collect();
        assert_eq!(ids, ["7zip.7zip", "Mozilla.Firefox", "Git.Git"]);
        assert_eq!(w.seen[1].0, "Mozilla Firefox (x64 tr)");
        let list = ["Name             Id               Version", "Mozilla Firefox  Mozilla.Firefox  149.0  150.0", "Long one         Some.Very.Long.Na… 1 2"].map(String::from);
        assert!(Winget::still_old("Mozilla.Firefox", &list) && !Winget::still_old("Git.Git", &list));
        assert!(Winget::still_old("Some.Very.Long.Name.Here", &list));
    }

    #[test]
    fn only_windows_own_link_is_taken_for_winget() {
        let store = Path::new(r"C:\Program Files\WindowsApps");
        let link = |tag: u32, parts: [&str; 3]| {
            let mut b = tag.to_le_bytes().to_vec();
            b.extend([0, 0, 0, 0, 3, 0, 0, 0]);
            b.extend(parts.iter().flat_map(|p| p.encode_utf16().chain([0])).flat_map(u16::to_le_bytes));
            b
        };
        const P: &str = "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe";
        const A: &str = "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe!winget";
        const F: &str = r"C:\Program Files\WindowsApps\Microsoft.DesktopAppInstaller_1.29.0.0_x64__8wekyb3d8bbwe\winget.exe";
        assert_eq!(leads_to(&link(0x8000_001B, [P, A, F]), store).as_deref(), Some(Path::new(F)));
        assert_eq!(leads_to(&link(0xA000_000C, [P, A, F]), store), None);
        assert_eq!(leads_to(&link(0x8000_001B, [P, A, r"C:\Users\Ada\winget.exe"]), store), None);
        assert_eq!(leads_to(&link(0x8000_001B, [P, A, r"C:\Program Files\WindowsApps\Microsoft.DesktopAppInstaller_x\..\..\y__8wekyb3d8bbwe\winget.exe"]), store), None);
        assert_eq!(leads_to(&link(0x8000_001B, ["Evil_1234", A, F]), store), None);
        assert_eq!(leads_to(b"MZ", store), None);
        // where there is one it passes, and it can be started from where it is
        println!("winget: {:?}", winget());
        if let Ok(w) = winget() {
            let (r, _) = crate::job::tests::a_run();
            let mut said = String::new();
            assert_eq!(tools::run_at(&r, &w, &["--version"], Says::Utf8, &mut |l| said += l).unwrap(), 0);
            assert!(said.starts_with('v'), "{said}");
        }
    }

    #[test]
    fn a_model_makes_a_folder_name() {
        assert_eq!(as_file_name("Lenovo Yoga Pro 7 (14AHP9)"), "Lenovo_Yoga_Pro_7_14AHP9");
        assert_eq!(as_file_name("  "), "PC");
        assert_eq!(as_file_name(r"..\x"), "x");
    }

    #[test]
    fn requests_come_as_json_and_only_known_ones() {
        let c: Care = serde_json::from_str(r#"{"do":"updatePause","days":35}"#).unwrap();
        assert_eq!(c, Care::UpdatePause { days: 35 });
        assert!(serde_json::from_str::<Care>(r#"{"do":"run","cmd":"x"}"#).is_err());
        assert!(Care::Boot { windows: "C:".into() }.needs_admin() && !Care::Scan { folder: "C:\\".into() }.needs_admin());
        assert!(a_windows("C:").is_ok() && a_windows("C:\\ /x").is_err() && a_windows("").is_err());
    }

    #[test]
    fn this_computer_is_read() {
        let n = now();
        assert!(n.hibernate || !n.fast_start);
        assert_eq!(utc().len(), 20);
    }

    #[test]
    fn the_steps_have_their_titles() {
        for c in [Care::Recovery, Care::Programs, Care::FastStart { on: true }, Care::UpdatePause { days: 0 }] {
            assert_eq!(steps(&c).len(), 1);
            assert!(!c.title().is_empty());
        }
        assert_eq!(steps(&Care::Files { windows: "C:".into() }).len(), 2);
    }
}
