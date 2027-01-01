/**
 * Numbers, sizes, times and paths for the UI (pure; tested with node --test). Turkish writes "1,2 GB" and "%45", English
 * "1.2 GB" and "45%".
 */
import type { Lang } from "./i18n";

const local = (s: string, lang: Lang): string => (lang === "tr" ? s.replace(".", ",") : s);

/** The percent sign around a number that is already written out. */
export function pctText(value: number | string, lang: Lang): string {
  return lang === "tr" ? `%${value}` : `${value}%`;
}

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** "800 B", "512 KB", "10,4 MB", "1,25 GB": three digits at most, no needless zeros after big numbers. */
export function size(bytes: number, lang: Lang): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  let n = bytes;
  let unit = 0;
  // 1023.9 KB must not become "1024 KB"
  while (n >= 999.5 && unit < UNITS.length - 1) {
    n /= 1024;
    unit++;
  }
  const digits = unit < 2 ? 0 : n < 10 ? 2 : n < 100 ? 1 : 0;
  return `${local(n.toFixed(digits), lang)} ${UNITS[unit]}`;
}

/** "84,2 MB/sn" / "84.2 MB/s" (the update's download). */
export function rate(bytesPerSecond: number, lang: Lang): string {
  return `${size(Math.max(0, bytesPerSecond), lang)}/${lang === "tr" ? "sn" : "s"}`;
}

/** "8 sn", "2 dk 15 sn", "1 sa 3 dk", "2 gün": at most two units. */
export function duration(seconds: number, lang: Lang): string {
  const s = Math.max(0, Math.round(seconds));
  const u = lang === "tr" ? { s: "sn", m: "dk", h: "sa", d: "gün" } : { s: "s", m: "min", h: "h", d: "d" };
  if (s < 60) return `${s} ${u.s}`;
  if (s < 3600) return `${Math.floor(s / 60)} ${u.m}${s % 60 && s < 600 ? ` ${s % 60} ${u.s}` : ""}`;
  if (s < 86400) return `${Math.floor(s / 3600)} ${u.h}${Math.floor((s % 3600) / 60) ? ` ${Math.floor((s % 3600) / 60)} ${u.m}` : ""}`;
  return `${Math.floor(s / 86400)} ${u.d}`;
}

/** "0:07", "12:45", "1:02:03". */
export function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const [h, m] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60)];
  const two = (n: number) => String(n).padStart(2, "0");
  return `${h ? `${h}:${two(m)}` : m}:${two(s % 60)}`;
}

/** "2026-12-30T11:05:00" (the clock on the wall when it was made). */
export function parseWhen(text: string): Date | null {
  const d = new Date(text);
  return /^\d{4}-\d\d-\d\dT/.test(text) && !Number.isNaN(d.getTime()) ? d : null;
}

/** A moment (milliseconds) as the clock on the wall says it, the way the app writes times. */
export function localTime(ms: number): string {
  return new Date(ms - new Date(ms).getTimezoneOffset() * 60_000).toISOString().slice(0, 19);
}

/** "30 Aralık 2026, 11:05" */
export function when(text: string, lang: Lang, time = true): string {
  const d = parseWhen(text);
  if (!d) return text;
  const day = d.toLocaleDateString(lang === "tr" ? "tr-TR" : "en-GB", { day: "numeric", month: "long", year: "numeric" });
  return time ? `${day}, ${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}` : day;
}

/** "bugün 11:05", "dün 09:12", "3 gün önce", then the date. */
export function ago(text: string, lang: Lang, now = new Date()): string {
  const d = parseWhen(text);
  if (!d) return text;
  const midnight = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((midnight(now) - midnight(d)) / 86_400_000);
  const clockText = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  if (days <= 0) return lang === "tr" ? `bugün ${clockText}` : `today ${clockText}`;
  if (days === 1) return lang === "tr" ? `dün ${clockText}` : `yesterday ${clockText}`;
  if (days < 31) return lang === "tr" ? `${days} gün önce` : `${days} days ago`;
  return when(text, lang, false);
}
export const daysSince = (text: string, now = new Date()): number => {
  const d = parseWhen(text);
  return d ? Math.floor((now.getTime() - d.getTime()) / 86_400_000) : Infinity;
};

const parts = (path: string): string[] => path.replace(/[\\/]+$/, "").split(/[\\/]/);
export const baseName = (path: string): string => parts(path).at(-1) ?? path;
/** The folder of a file: "D:\\Yedek\\a.wim" -> "D:\\Yedek". */
export function folderOf(path: string): string {
  const p = parts(path).slice(0, -1);
  return p.length === 1 ? `${p[0]}\\` : p.join("\\");
}
/** "D:\\Yedek" + "a.wim" */
export const join = (folder: string, name: string): string => `${folder.replace(/[\\/]+$/, "")}\\${name}`;
/** The drive a path is on: "D:". */
export const driveOf = (path: string): string => (/^[A-Za-z]:/.test(path) ? path.slice(0, 2).toUpperCase() : "");

/** The end of a long path, cut at a folder: "…\\Yedekler\\Laptop". */
export function shortPath(path: string, max: number): string {
  if (path.length <= max) return path;
  const p = parts(path);
  let out = p.pop() ?? "";
  while (p.length && out.length + p.at(-1)!.length + 3 <= max) out = `${p.pop()}\\${out}`;
  return `…\\${out}`;
}

/** Upper and lower case like Windows' file names, for comparing paths. */
export const samePath = (a: string, b: string): boolean => a.replace(/[\\/]+$/, "").toLowerCase() === b.replace(/[\\/]+$/, "").toLowerCase();
