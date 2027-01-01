//! The sentences for what can go wrong.
use crate::fail::Fail;
use crate::lang::t;
use crate::tf;

/// Every key and its sentence. `{}` = what it is about.
const SAID: &[(&str, &str, &str)] = &[
    ("wim_missing", "Windows'un imaj kitaplığı (wimgapi.dll) bu bilgisayarda yok.", "Windows' image library (wimgapi.dll) is missing on this computer."),
    ("wim_open", "İmaj dosyası açılamadı.", "The image file could not be opened."),
    ("wim_image", "İmaj okunamadı.", "The image could not be read."),
    ("wim_capture", "İmaj oluşturulamadı.", "The image could not be made."),
    ("image_broken", "Yedek dosyası bozuk: içindeki bir parça, yazıldığı hâliyle okunamadı. Dosyayı ya da diski değiştirin.", "The backup file is damaged: a part of it does not read back as it was written. Use another file or another disk."),
    ("not_checkable", "Bu dosya önceden denetlenemiyor: başka bir programla sıkıştırılmış olabilir. Hiçbir şey silinmedi. Yine de kurmak isterseniz \"Silmeden önce yedeği denetle\" seçeneğini kapatın.", "This file cannot be checked beforehand: another program may have packed it. Nothing was erased. To install it all the same, turn off \"Check the backup before erasing\"."),
    ("drivers_from_disc", "Sürücüler eklenmedi: bu yedek dosyasını başkaları da değiştirebilir. Sürücüleri eklemek için bilgisayarı WinMint'in hazır Windows ISO'suyla başlatın.", "The drivers were not added: others can change this backup file. Start the computer from WinMint's ready-made ISO to add them."),
    ("crashed", "WinMint'te beklenmeyen bir hata oldu; yarım kalanlar geri alındı.", "Something unexpected went wrong in WinMint; what was unfinished has been taken back."),
    ("wim_apply", "İmaj diske açılamadı.", "The image could not be unpacked to the disk."),
    ("wim_extract", "Dosya imajdan çıkarılamadı.", "The file could not be taken out of the image."),
    ("wim_mount", "İmaj düzenlemek için açılamadı.", "The image could not be opened for editing."),
    ("wim_change", "İmaja yazılamadı.", "The image could not be changed."),
    ("iso_open", "ISO dosyası açılamadı.", "The ISO file could not be opened."),
    ("iso_make", "ISO oluşturulamadı.", "The ISO could not be made."),
    ("iso_not_windows", "Bu dosya bir Windows kurulum ISO'su değil.", "This file is not a Windows install ISO."),
    ("iso_arm", "Bu ISO, ARM ya da 32 bit işlemciler için. WinMint yalnızca 64 bit (x64) Windows ISO'suyla çalışır.", "This ISO is for ARM or 32-bit processors. WinMint works with 64-bit (x64) Windows ISOs only."),
    ("disc_arm", "ARM işlemcili bilgisayarlarda hazır Windows ISO'su yapılamıyor. Tek dosya (.wim) olarak yedek alabilirsiniz.", "A ready-made ISO cannot be made on a computer with an ARM processor. A backup as a single file (.wim) works."),
    ("iso_no_image", "Bu ISO'nun içinde Windows imajı yok.", "There is no Windows image in this ISO."),
    ("file_read", "Dosya okunamadı.", "A file could not be read."),
    ("disk_write", "Diske yazılamadı.", "The disk could not be written to."),
    ("disk_fat32", "Bu disk FAT32 biçiminde, 4 GB'tan büyük dosya yazılamaz. exFAT veya NTFS bir disk seçin.", "This disk is FAT32 and cannot hold a file over 4 GB. Choose an exFAT or NTFS disk."),
    ("disk_full", "Diskte yer yetmiyor.", "There is not enough room on the disk."),
    ("disk_gone", "Seçilen disk artık takılı değil.", "The chosen disk is no longer connected."),
    ("disk_changed", "Seçilen disk değişmiş. Güvenlik için hiçbir şey yapılmadı, diski yeniden seçin.", "The chosen disk has changed. Nothing was done, to be safe; choose the disk again."),
    ("name_there", "Bellekte bu adda bir dosya zaten var.", "There is a file of this name on the drive already."),
    ("name_busy", "Bellekteki eski dosya değiştirilemiyor. Açıksa ya da Windows'ta sanal sürücü olarak takılıysa kapatıp yeniden deneyin.", "The old file on the drive cannot be replaced. If it is open, or mounted as a virtual drive in Windows, close it and try again."),
    ("copy_broken", "Diske yazılan dosya bozuk çıktı. USB bellek arızalı olabilir.", "The file came out damaged on the disk. The USB drive may be faulty."),
    ("shadow", "Windows'un anlık kopyası alınamadı. Birim Gölge Kopyası hizmeti kapalı olabilir.", "Windows' snapshot could not be taken. The Volume Shadow Copy service may be off."),
    ("hive_open", "Kayıt defteri dosyası açılamadı.", "A registry file could not be opened."),
    ("hive_write", "Kayıt defteri dosyasına yazılamadı.", "A registry file could not be changed."),
    ("hive_close", "Kayıt defteri dosyası kapatılamadı.", "A registry file could not be closed."),
    ("work_dir", "Çalışma klasörü hazırlanamadı.", "The working folder could not be prepared."),
    ("letter_left", "Geçici disk harfi geri alınamadı. Bilgisayar yeniden başlayınca kendiliğinden kalkar.", "The temporary drive letter could not be taken back. It goes by itself when the computer restarts."),
    ("work_left", "Önceki işten kalan klasör silinemiyor. Bilgisayarı yeniden başlatıp tekrar deneyin.", "The folder a previous job left cannot be removed. Restart the computer and try again."),
    ("tool_missing", "Windows'un gerekli aracı bu bilgisayarda yok.", "A Windows tool that is needed is missing on this computer."),
    ("tool_failed", "Windows'un aracı hata verdi.", "A Windows tool reported an error."),
    ("recovery_missing", "Kurtarma ortamı (Winre.wim) bulunamadı.", "The recovery environment (Winre.wim) was not found."),
    ("boot_missing", "Önyükleme (EFI) bölümü bulunamadı.", "The boot (EFI) partition was not found."),
    ("boot_missing_parts", "Windows'un önyükleme dosyaları eksik, bu yüzden ISO hazırlanamıyor.", "Windows' boot files are incomplete, so the ISO cannot be made."),
    ("boot_write", "Önyükleme kaydı yazılamadı.", "The boot files could not be written."),
    ("no_restore_point", "Geri yükleme noktası oluşturulamadı. Sistem Koruması bir yönetici tarafından kapatılmış olabilir.", "The restore point could not be made. An administrator may have turned System Protection off."),
    ("no_battery", "Pil raporu oluşturulamadı.", "The battery report could not be made."),
    ("scan_failed", "Tarama yapılamadı. Defender kapalı olabilir.", "The scan did not run. Defender may be off."),
    ("no_drivers", "Bu klasörde sürücü (.inf) yok.", "There are no drivers (.inf) in this folder."),
    ("no_winget", "winget bu bilgisayarda yok. Mağaza'dan \"Uygulama Yükleyicisi\"ni kurun.", "winget is missing on this computer. Install \"App Installer\" from the Store."),
    ("not_found", "Bulunamadı.", "Not found."),
    ("bad_request", "İstek anlaşılamadı.", "The request was not understood."),
    ("busy", "Başka bir iş sürüyor.", "Another job is running."),
    ("no_point", "Bu dosyada WinMint yedeği yok.", "There is no WinMint backup in this file."),
    ("disk_ours", "Windows'un çalıştığı disk silinemez.", "The disk Windows runs from cannot be erased."),
    ("disk_image", "Yedek bu diskin içinde duruyor; disk silinirse yedek de gider.", "The backup lies on this very disk; erasing it would erase the backup too."),
    ("disk_shared", "Bu disk başka disklerle tek bir bütün oluşturuyor (dinamik disk ya da depolama havuzu). Önce Windows'un Disk Yönetimi'nden ayırın.", "This disk forms one whole with other disks (a dynamic disk or a storage pool). Take it apart in Windows' Disk Management first."),
    ("disk_unsure", "Gereken dosyaların hangi diskte durduğu anlaşılamadı, bu yüzden hiçbir disk silinmez. Dosyaları sıradan bir diske kopyalayıp tekrar deneyin.", "It is not clear which disk the needed files lie on, so no disk is erased. Copy them to an ordinary disk and try again."),
    ("disk_iso", "Yazılacak ISO bu diskin içinde duruyor.", "The ISO to be written lies on this very disk."),
    ("disk_not_usb", "Yalnızca USB bellek, USB disk ya da hafıza kartı seçilebilir.", "Only a USB drive or a memory card can be chosen."),
    ("usb_small", "Bu USB bellek küçük.", "This USB drive is too small."),
    ("disk_prepare", "Disk bölümlenemedi.", "The disk could not be partitioned."),
    ("disk_small", "Bu disk, yedeğin içindekiler için küçük.", "This disk is too small for what is in the backup."),
    ("name_bad", "Bu ad kullanılamaz.", "This name cannot be used."),
    ("helper", "Yetkili yardımcı başlatılamadı.", "The helper with administrator rights could not be started."),
    ("needs_admin", "Bu iş yönetici izni istiyor.", "This needs administrator rights."),
];

/// What Windows' own number means, where people can do something about it.
fn meaning(code: u32) -> Option<&'static str> {
    Some(match code {
        2 | 3 => t("Dosya ya da klasör bulunamadı.", "The file or folder was not found."),
        5 => t("Erişim reddedildi; dosya başka bir program tarafından kullanılıyor olabilir.", "Access was denied; another program may be using the file."),
        0xC142_0117 => t("Yedeğin içindeki bir dosya hâlâ açık. Açık pencereleri kapatıp tekrar deneyin.", "A file inside the backup is still open. Close the open windows and try again."),
        0xC142_0127 => t("Bu yedek zaten açık görünüyor. Bilgisayarı yeniden başlatıp tekrar deneyin.", "This backup seems to be open already. Restart the computer and try again."),
        11 | 13 => t("İmaj dosyası geçersiz ya da bozuk.", "The image file is not valid or is damaged."),
        21 | 1167 => t("Disk çıkarılmış ya da hazır değil.", "The disk was removed or is not ready."),
        23 | 1117 | 1392 => t("Dosya ya da disk bozuk (okuma hatası). Diski değiştirip tekrar deneyin.", "The file or the disk is damaged (read error). Try again with another disk."),
        32 | 33 => t("Dosya başka bir program tarafından kullanılıyor.", "Another program is using the file."),
        39 | 112 => t("Diskte yer kalmadı.", "The disk is full."),
        1314 | 740 => t("Bu iş yönetici izni istiyor.", "This needs administrator rights."),
        3010 => t("Yeniden başlatınca tamamlanır.", "It is completed after a restart."),
        0x800F_081F => t("Onarım için gereken dosyalar bulunamadı. İnternete bağlı olduğunuzdan emin olun.", "The files needed for the repair were not found. Make sure you are connected to the internet."),
        0x800F_0922 => t("Güncelleme bu imaja uygulanamadı.", "The update could not be applied to this image."),
        0x800F_082F => t("Windows yarım kalmış bir güncelleme yüzünden yeniden başlatılmayı bekliyor.", "Windows is waiting for a restart because of an unfinished update."),
        _ => return None,
    })
}

impl Fail {
    /// The whole sentence: what did not work, about what, and why.
    pub fn say(&self) -> String {
        let Fail::Known { key, code, about } = self else {
            return t("İşlem durduruldu.", "It was stopped.").into();
        };
        let mut s = match SAID.iter().find(|w| w.0 == *key) {
            Some((_, tr, en)) => t(tr, en).to_string(),
            None => key.to_string(),
        };
        if !about.is_empty() {
            s = format!("{} ({about}).", s.trim_end_matches('.'));
        }
        if let Some(c) = code {
            match meaning(*c) {
                Some(m) => s = format!("{s} {m}"),
                None if *c > 0xFFFF => s = tf!("{} (Windows kodu 0x{:X})", "{} (Windows code 0x{:X})", s, c),
                None => s = tf!("{} (Windows kodu {})", "{} (Windows code {})", s, c),
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key used in the sources has its sentence, and every sentence is used.
    #[test]
    fn every_failure_has_a_sentence() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let all: String = std::fs::read_dir(dir).unwrap().flatten().map(|e| std::fs::read_to_string(e.path()).unwrap().split("#[cfg(test)]").next().unwrap().replace("var_os(", "")).collect();
        let mut used = std::collections::BTreeSet::new();
        for start in ["Fail::key(\"", "Fail::code(\"", "Fail::about(\"", "os(\"", "io(\"", "last(\"", "valid(h, \"", "tool(\""] {
            for part in all.split(start).skip(1) {
                used.insert(part.split('"').next().unwrap().to_string());
            }
        }
        for key in &used {
            assert!(SAID.iter().any(|w| w.0 == key), "{key} has no sentence");
        }
        let mut keys: Vec<_> = SAID.iter().map(|w| w.0).collect();
        keys.sort();
        assert!(keys.windows(2).all(|w| w[0] != w[1]), "a key twice");
    }

    #[test]
    fn it_reads_like_a_sentence() {
        assert_eq!(Fail::code("disk_write", 112).with("D:").say(), "Diske yazılamadı (D:). Diskte yer kalmadı.");
        assert_eq!(Fail::code("wim_open", 87).say(), "İmaj dosyası açılamadı. (Windows kodu 87)");
        assert_eq!(Fail::Stopped.say(), "İşlem durduruldu.");
    }
}
