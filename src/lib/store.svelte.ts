/**
 * The UI's copy of the app's state. The app owns everything (settings, the job, what was done); the window shows the last
 * state it got and sends changes back. A changed setting shows at once and is saved at once; until the app has answered
 * for it, the states that arrive meanwhile do not overwrite it. What the computer is like is asked for when the window
 * opens, when it comes to the front again and after every job.
 */
import type { AppView, BackupPrefs, CleanPrefs, Drive, Found, Health, IsoInfo, JobView, Pc, Request, Settings, Toast } from "./api";
import { backupPrefs, cleanPrefs } from "./asks";
import { call, errorKey, onJob, onNotify, onOpenPage, onOpenSettings, onState, type Command } from "./backend";
import type { CarePage } from "./catalog";
import { driveOf } from "./format";
import { t, type Lang } from "./i18n";
import { detectSystemLang, resolveAccent, resolveDesign, resolveLang, resolveTheme } from "./prefs";

export type Page = "home" | "backup" | "restore" | "clean" | "usb" | CarePage | "job";
export type View = Page | "settings";
export const PAGES: readonly Page[] = ["home", "backup", "restore", "clean", "usb", "repair", "update", "security", "job"];
export type Section = "general" | "folders" | "update" | "about";
export const SECTIONS: readonly Section[] = ["general", "folders", "update", "about"];

/** The dialog over the window. */
export type Panel = { kind: "stop" } | { kind: "quit" } | null;

/** A notice at the bottom of the window. */
export interface WindowToast {
  seq: number;
  kind: Toast["kind"];
  /** A dictionary key (filled with `arg`) or a ready text. */
  text: string;
  arg: string;
  action: string;
  actionLabel: string;
  path: string;
  ms: number;
}

let toastSeq = 1;

class Store {
  app = $state.raw<AppView | null>(null);
  /** The settings as shown (may be ahead of `app.settings` while a save is on its way). */
  settings = $state<Settings | null>(null);
  systemDark = $state(false);
  systemLang: Lang = detectSystemLang(typeof navigator !== "undefined" ? navigator.language : "");
  view = $state<View>("home");
  section = $state<Section>("general");
  panel = $state<Panel>(null);

  pc = $state.raw<Pc | null>(null);
  /** null = not looked yet */
  found = $state.raw<Found[] | null>(null);
  /** null = not asked yet */
  health = $state.raw<Health[] | null>(null);
  job = $state.raw<JobView | null>(null);
  /** When the job's view arrived (performance.now): the clock goes on between two of them. */
  jobAt = $state(0);

  /** What is chosen on the two big pages; kept in the settings. */
  backup = $state<BackupPrefs | null>(null);
  clean = $state<CleanPrefs | null>(null);
  /** The drive whose Windows is backed up. */
  source = $state("");
  /** The name of this point; empty = the date (Backup.svelte). */
  pointName = $state("");
  iso = $state.raw<IsoInfo | null>(null);
  /** The disc that goes onto a USB drive. */
  usbIso = $state("");

  toast = $state<WindowToast | null>(null);

  lang = $derived<Lang>(this.app?.lang ?? resolveLang(this.settings?.language ?? "auto", this.systemLang));
  theme = $derived<"dark" | "light">(resolveTheme(this.settings?.theme ?? "system", this.systemDark));
  design = $derived(resolveDesign(this.settings?.design));
  accent = $derived(resolveAccent(this.settings?.accent));
  /** The Windows installations of this computer. */
  windows = $derived(this.pc?.drives.filter((d) => d.windows) ?? []);
  running = $derived(!!this.job?.running);

  /** Sent, the app has not answered yet. */
  #sending: Partial<Settings> = {};
  #toastTimer: ReturnType<typeof setTimeout> | null = null;
  #saveTimer: ReturnType<typeof setTimeout> | null = null;
  #looking = false;
  #feeling = false;
  #looked = 0;
  /** The page a job was started from: "Tamam" leads back there. */
  #from: Page = "home";

  async init(): Promise<void> {
    if (typeof window !== "undefined" && window.matchMedia) {
      const mq = window.matchMedia("(prefers-color-scheme: dark)");
      this.systemDark = mq.matches;
      mq.addEventListener("change", (e) => (this.systemDark = e.matches));
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "visible" && performance.now() - this.#looked > 20_000) void this.look();
      });
    }
    await onState((s) => this.apply(s));
    await onJob((j) => this.takeJob(j));
    await onNotify((t) => this.showToast(t));
    await onOpenSettings(() => {
      this.section = "general";
      this.view = "settings";
    });
    await onOpenPage((page) => (PAGES as readonly string[]).includes(page) && this.go(page as Page));
    await this.refresh();
    this.takeJob((await this.cmd<JobView | null>("job")) ?? null);
    if (this.job) this.view = "job";
    await this.look();
  }

  apply(s: AppView): void {
    this.app = s;
    this.settings = { ...s.settings, ...this.#sending };
  }

  async refresh(): Promise<void> {
    try {
      this.apply(await call<AppView>("get_state"));
    } catch (e) {
      this.say("error", errorKey(e));
    }
  }

  go(view: View): void {
    this.view = view;
  }

  // ---------------------------------------------------------------- the computer and its backups

  /** Asks anew what this computer is like and which backups there are. */
  async look(): Promise<void> {
    if (this.#looking) return;
    this.#looking = true;
    try {
      // (a hanging disk holds nothing up)
      const disks = Promise.race([this.lookAtDisks(), new Promise((r) => setTimeout(r, 700))]);
      const pc = await call<Pc>("pc");
      await disks;
      this.pc = pc;
      if (!this.windows.some((d) => d.letter === this.source)) this.source = this.pc.system;
      this.#draft();
      this.found = await call<Found[]>("backups");
    } catch (e) {
      this.say("error", errorKey(e));
      this.found ??= [];
    } finally {
      this.#looking = false;
      this.#looked = performance.now();
    }
  }
  /** How the disks are. Asked beside the rest: nothing waits for it. */
  async lookAtDisks(): Promise<void> {
    if (this.#feeling) return;
    this.#feeling = true;
    this.health = (await call<Health[]>("disk_health").catch(() => null)) ?? this.health;
    this.#feeling = false;
  }
  /** The letters of disks that may fail. */
  get failing(): string[] {
    return (this.health ?? []).filter((h) => h.state === "bad").flatMap((h) => h.letters);
  }
  /** The Windows on this disk that can be backed up. */
  windowsOn(h: Health): string | null {
    return this.windows.find((d) => h.letters.includes(d.letter))?.letter ?? null;
  }
  /** The backup page, for this Windows. */
  backUp(letter: string): void {
    this.source = letter;
    this.go("backup");
  }
  async lookForBackups(): Promise<void> {
    this.found = null;
    this.found = (await this.cmd<Found[]>("backups")) ?? [];
  }

  #draft(again = false): void {
    if (!this.pc || !this.settings) return;
    if (again || !this.backup) this.backup = backupPrefs(this.settings.backup, this.pc, t(this.lang, "folderBackups"), this.failing);
    if (again || !this.clean) this.clean = cleanPrefs(this.settings.clean, this.pc, t(this.lang, "folderDiscs"), this.failing);
  }
  /** What is chosen on a page is kept a moment after the last change. */
  keep(): void {
    if (this.#saveTimer !== null) clearTimeout(this.#saveTimer);
    this.#saveTimer = setTimeout(() => {
      this.#saveTimer = null;
      if (this.backup && this.clean) void this.set({ backup: $state.snapshot(this.backup), clean: $state.snapshot(this.clean) });
    }, 700);
  }
  setBackup(change: Partial<BackupPrefs>): void {
    if (this.backup) Object.assign(this.backup, change);
    this.keep();
  }
  setClean(change: Partial<CleanPrefs>): void {
    if (this.clean) Object.assign(this.clean, change);
    this.keep();
  }
  /** The drive a path lies on, if it is there. */
  driveAt(path: string): Drive | null {
    return this.pc?.drives.find((d) => d.letter === driveOf(path)) ?? null;
  }

  // ---------------------------------------------------------------- the job

  takeJob(j: JobView | null): void {
    const before = this.job;
    this.job = j;
    this.jobAt = performance.now();
    if (j?.ready && !before?.ready) void this.cmd("open_folder", { path: j.ready });
    if (before?.running && j && !j.running) {
      void this.look();
      if (this.panel?.kind === "stop" || this.panel?.kind === "quit") this.panel = null;
    }
  }

  async start(request: Request): Promise<boolean> {
    if (this.running) {
      this.say("info", "busy");
      return false;
    }
    if (this.view !== "job" && this.view !== "settings") this.#from = this.view;
    this.view = "job";
    try {
      await call("start", { request });
      return true;
    } catch (e) {
      // (pressed twice: the first one runs)
      if (errorKey(e) === "busy") return false;
      this.view = this.#from;
      this.job = null;
      this.say("error", errorKey(e));
      return false;
    }
  }
  /** "Tamam" under a finished job. */
  async closeJob(): Promise<void> {
    this.view = this.#from;
    await this.cmd("close_job");
  }

  // ---------------------------------------------------------------- settings

  /** Change settings: shown at once, saved at once. */
  async set(values: Partial<Settings>): Promise<boolean> {
    if (!this.settings) return false;
    this.settings = { ...this.settings, ...values };
    this.#sending = { ...this.#sending, ...values };
    let ok = true;
    try {
      await call("set_settings", { values });
    } catch (e) {
      ok = false;
      this.say("error", errorKey(e));
    }
    const rest: Record<string, unknown> = { ...this.#sending };
    for (const [k, v] of Object.entries(values)) if (rest[k] === v) delete rest[k];
    this.#sending = rest as Partial<Settings>;
    await this.refresh();
    return ok;
  }
  async reset(): Promise<void> {
    if ((await this.cmd("reset_settings")) === undefined) return;
    await this.refresh();
    this.#draft(true);
    this.say("success", "reset_done");
  }

  /** Run a command; a failure becomes a notice. Returns undefined on failure. */
  async cmd<T>(cmd: Command, args?: Record<string, unknown>): Promise<T | undefined> {
    try {
      return await call<T>(cmd, args);
    } catch (e) {
      this.say("error", errorKey(e));
      return undefined;
    }
  }

  // ---------------------------------------------------------------- notices

  /** A notice from the app (a dictionary key with its argument). What a job did stands on its page already. */
  showToast(t: Toast): void {
    if (t.key === "quit_busy") {
      this.panel = { kind: "quit" };
      return;
    }
    if (t.key.startsWith("job_") && this.view === "job") return;
    this.toast = { seq: toastSeq++, kind: t.kind, text: t.key, arg: t.arg, action: t.action === "show" ? "" : t.action, actionLabel: "", path: t.path, ms: t.ms || 4000 };
    this.#arm();
  }

  /** A notice of the window itself; `text` is a key or a ready sentence. */
  say(kind: Toast["kind"], text: string, extra: Partial<WindowToast> = {}): void {
    this.toast = { seq: toastSeq++, kind, text, arg: "", action: "", actionLabel: "", path: "", ms: kind === "error" ? 7000 : 3500, ...extra };
    this.#arm();
  }

  hideToast(): void {
    if (this.#toastTimer !== null) clearTimeout(this.#toastTimer);
    this.#toastTimer = null;
    this.toast = null;
  }

  /** Hovering a notice holds it; leaving it starts its time again. */
  holdToast(hold: boolean): void {
    if (hold) {
      if (this.#toastTimer !== null) clearTimeout(this.#toastTimer);
      this.#toastTimer = null;
    } else this.#arm();
  }

  #arm(): void {
    if (this.#toastTimer !== null) clearTimeout(this.#toastTimer);
    const seq = this.toast?.seq;
    this.#toastTimer = setTimeout(() => {
      if (this.toast?.seq === seq) this.toast = null;
    }, this.toast?.ms ?? 4000);
  }

  /** Window commands answer with nothing. */
  async win(cmd: "window_minimize" | "window_toggle_maximize" | "window_hide" | "window_start_drag" | "quit_app"): Promise<void> {
    try {
      await call(cmd);
    } catch {
      /* the window commands are best effort */
    }
  }
}

export const store = new Store();
