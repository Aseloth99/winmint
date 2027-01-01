/**
 * From what was chosen on a page to what the job is asked for, and what is still missing (pure; tested with node --test).
 * The core checks everything again.
 */
import type { BackupAsk, BackupPrefs, CleanAsk, CleanPrefs, Drive, Found, Pc } from "./api";
import { EXTRAS, TRACES, WORTHLESS } from "./catalog";
import { driveOf, join, samePath } from "./format";
import type { Key } from "./i18n";

const text = (v: unknown, or = ""): string => (typeof v === "string" ? v : or);
const flag = (v: unknown, or: boolean): boolean => (typeof v === "boolean" ? v : or);
const list = (v: unknown, or: string[]): string[] => (Array.isArray(v) && v.every((x) => typeof x === "string") ? (v as string[]) : or);

/** A name for a file out of a computer's: "Lenovo-Yoga-Pro-7". */
export function fileFrom(name: string, or: string): string {
  const s = name.replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-+|-+$/g, "").slice(0, 60);
  return s || or;
}

/** The disk with the most room that Windows does not run from; else the one with the most room. */
/** `failing`: the letters on disks that may fail: nothing is kept there unless there is nowhere else. */
export function bestDrive(pc: Pc, failing: string[] = []): Drive | null {
  const big = pc.drives.filter((d) => d.format !== "FAT32" && d.format !== "FAT");
  const sound = big.filter((d) => !failing.includes(d.letter));
  const all = sound.length ? sound : big;
  const others = all.filter((d) => d.letter !== pc.system);
  const most = (l: Drive[]) => l.reduce<Drive | null>((a, d) => (!a || d.free > a.free ? d : a), null);
  return most(others) ?? most(all);
}

export function backupPrefs(kept: Partial<BackupPrefs>, pc: Pc, word: string, failing: string[] = []): BackupPrefs {
  const drive = bestDrive(pc, failing);
  const folder = text(kept.folder);
  return {
    folder: folder && pc.drives.some((d) => d.letter === driveOf(folder)) ? folder : drive ? join(`${drive.letter}\\`, `WinMint ${word}`) : "",
    file: text(kept.file) || fileFrom(pc.model, "Windows"),
    make: kept.make === "disc" ? "disc" : "image",
    add: flag(kept.add, true),
    small: flag(kept.small, true),
    check: flag(kept.check, true),
    recovery: flag(kept.recovery, true),
    leaveOut: list(kept.leaveOut, WORTHLESS).filter((k) => TRACES.some((t) => t.id === k)),
  };
}

/** Which of the three ways to treat personal things this list is. */
export function traceWay(leaveOut: string[]): "all" | "none" | "own" {
  if (leaveOut.length === TRACES.length) return "none";
  return leaveOut.length === WORTHLESS.length && WORTHLESS.every((k) => leaveOut.includes(k)) ? "all" : "own";
}

/** A name Windows takes for a file (backup.rs good_name). */
export function goodFile(name: string): boolean {
  const base = name.split(".")[0].trim().toUpperCase();
  // eslint-disable-next-line no-control-regex
  return !!name.trim() && name.length <= 100 && !/^(CON|PRN|AUX|NUL|COM\d|LPT\d)$/.test(base) && !/[. ]$/.test(name) && !name.startsWith(" ") && !/[<>:"/\\|?*\x00-\x1f]/.test(name);
}
/** An account's name as Windows takes it (clean.rs good_account). */
export const goodAccount = (name: string): boolean => name.length <= 20 && !name.endsWith(".") && !/["/\\[\]:;|=,+*?<>@%]/.test(name) && !/^(administrator|guest|system|none|yönetici|konuk|defaultaccount)$/i.test(name);
/** A computer's name as the network takes it (deploy.rs good_computer). */
export const goodComputer = (name: string): boolean => /^(?!-)(?!\d+$)[A-Za-z0-9-]{1,15}$/.test(name) && !name.endsWith("-");
/** winget's ids (clean.rs good_id). */
export const goodId = (id: string): boolean => /^[A-Za-z0-9._+][A-Za-z0-9._+-]{0,127}$/.test(id) && id.includes(".");

/** The backup file this one would be added to. */
export const existing = (p: Pick<BackupPrefs, "folder" | "file">, found: Found[]): Found | null => found.find((f) => samePath(f.path, join(p.folder, `${p.file}.wim`))) ?? null;

/** Do backups in this file hold personal things that the new one leaves out? Then the file is as private as before. */
export const mixed = (there: Found | null, leaveOut: string[]): boolean => !!there && there.points.some((p) => leaveOut.some((k) => !WORTHLESS.includes(k) && !p.leftOut.includes(k)));

/** What keeps the backup from starting; null = nothing. */
export function backupMissing(p: BackupPrefs, name: string, target: Drive | null, least: number): Key | null {
  if (!p.folder) return "needFolder";
  if (!goodFile(p.file)) return "needFile";
  if (!name.trim()) return "needName";
  if (!target) return "needDrive";
  if (target.format === "FAT32" || target.format === "FAT") return "needNotFat";
  if (least && target.free < least) return "needRoom";
  return null;
}

export const backupAsk = (p: BackupPrefs, source: string, name: string, there: Found | null): BackupAsk => ({
  source,
  folder: p.folder,
  file: p.file.trim(),
  make: p.make,
  add: p.make === "image" && p.add && !!there,
  name: name.trim(),
  small: p.small,
  check: p.check,
  recovery: p.recovery || p.make === "disc",
  leaveOut: p.leaveOut,
  setup: null,
});

export function cleanPrefs(kept: Partial<CleanPrefs>, pc: Pc, word: string, failing: string[] = []): CleanPrefs {
  const drive = bestDrive(pc, failing);
  const folder = text(kept.folder);
  return {
    folder: folder && pc.drives.some((d) => d.letter === driveOf(folder)) ? folder : drive ? join(`${drive.letter}\\`, `WinMint ${word}`) : "",
    file: text(kept.file) || "Windows-WinMint",
    region: text(kept.region) || pc.region || "tr-TR",
    timeZone: text(kept.timeZone) || pc.timeZone,
    account: text(kept.account),
    computer: text(kept.computer),
    oldComputer: flag(kept.oldComputer, false),
    privacy: flag(kept.privacy, true),
    noEncryption: flag(kept.noEncryption, false),
    without: list(kept.without, []).filter((g) => EXTRAS.some((e) => e.id === g)),
    programs: list(kept.programs, []).filter(goodId),
    drivers: list(kept.drivers, []),
    check: flag(kept.check, true),
  };
}

export function cleanMissing(p: CleanPrefs, iso: string, target: Drive | null, isoSize: number): Key | null {
  if (!iso) return "needIso";
  if (p.account.trim() && !goodAccount(p.account.trim())) return "needAccount";
  if (p.computer.trim() && !goodComputer(p.computer.trim())) return "needComputer";
  if (!p.folder) return "needFolder";
  if (!goodFile(p.file)) return "needFile";
  if (!target) return "needDrive";
  if (target.format === "FAT32" || target.format === "FAT") return "needNotFat";
  if (target.free < isoSize * 1.05) return "needRoom";
  return null;
}

export const cleanAsk = (p: CleanPrefs, iso: string): CleanAsk => ({
  iso,
  folder: p.folder,
  file: p.file.trim(),
  region: p.region,
  timeZone: p.timeZone,
  account: p.account.trim() || null,
  computer: p.computer.trim() || null,
  oldComputer: p.oldComputer,
  privacy: p.privacy,
  noEncryption: p.noEncryption,
  without: EXTRAS.filter((e) => p.without.includes(e.id)).flatMap((e) => e.packages),
  programs: p.programs,
  drivers: p.drivers,
  check: p.check,
});

/** How long it will still take, in milliseconds, by the speed of the last stretch (the steps of a job are not equally
 *  quick); null while there is nothing to go by. */
export class Pace {
  #marks: { percent: number; ms: number }[] = [];

  left(percent: number, ms: number): number | null {
    const m = this.#marks;
    if (percent < 4) m.length = 0; // (the checks at the beginning take no time and say nothing)
    if (percent < 4) return null;
    if (m.length && (percent < m[m.length - 1].percent || ms < m[0].ms)) m.length = 0; // (another job)
    if (!m.length || percent >= m[m.length - 1].percent + 1) m.push({ percent, ms });
    while (m.length > 2 && percent - m[1].percent >= 8) m.shift();
    const done = percent - m[0].percent;
    const took = ms - m[0].ms;
    // (nothing has moved for a good while: whoever guesses now guesses wrong)
    if (ms - m[m.length - 1].ms > Math.max(30_000, took / 2)) return null;
    return done >= 2 && percent < 100 && took > 10_000 ? (took * (100 - percent)) / done : null;
  }
}
