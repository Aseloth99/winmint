/**
 * The only door to the Rust app. Inside the app it is Tauri's `invoke` and the "wm://..." events; in the vite dev
 * server without Tauri (screenshots, layout work) a mock answers instead. The mock is imported dynamically behind
 * `import.meta.env.DEV`, so a production build does not contain it.
 */
import type { AppView, JobView, NoticeView, Toast, TrayMenuState, UpdateStatus } from "./api";

/** Every command the app offers (tests check that both sides agree). */
export const COMMANDS = [
  "get_state",
  "set_settings",
  "reset_settings",
  "set_autostart",
  "pc",
  "disks",
  "sticks",
  "disk_health",
  "backups",
  "look_into_backup",
  "guess",
  "look_into_iso",
  "time_zones",
  "start",
  "job",
  "job_lines",
  "stop_job",
  "close_job",
  "pick_folder",
  "pick_file",
  "forget_place",
  "open_folder",
  "show_file",
  "read_log",
  "on_battery",
  "open_tool",
  "open_data_folder",
  "open_link",
  "quit_anyway",
  "notice_state",
  "notice_size",
  "notice_hide",
  "notice_action",
  "window_minimize",
  "window_toggle_maximize",
  "window_hide",
  "window_start_drag",
  "quit_app",
  "get_update",
  "check_update_now",
  "start_update",
  "install_update_now",
  "cancel_update",
  "decline_update",
  "tray_menu_state",
  "tray_menu_action",
  "tray_menu_size",
  "tray_menu_hide",
] as const;
export type Command = (typeof COMMANDS)[number];

export const STATE_EVENT = "wm://state";
export const JOB_EVENT = "wm://job";
export const UPDATE_EVENT = "wm://update";
export const OPEN_UPDATE_EVENT = "wm://open-update";
export const OPEN_SETTINGS_EVENT = "wm://open-settings";
export const OPEN_PAGE_EVENT = "wm://open-page";
export const NOTIFY_EVENT = "wm://notify";
export const TOAST_EVENT = "wm://toast";
export const MENU_STATE_EVENT = "wm://menu-state";
export const MENU_SHOWN_EVENT = "wm://menu-shown";

type Off = () => void;

export interface Backend {
  call(cmd: Command, args?: Record<string, unknown>): Promise<unknown>;
  onState(cb: (s: AppView) => void): Promise<Off>;
  /** The job as it is now; null = there is none. */
  onJob(cb: (j: JobView | null) => void): Promise<Off>;
  onUpdate(cb: (u: UpdateStatus) => void): Promise<Off>;
  onOpenUpdate(cb: () => void): Promise<Off>;
  onOpenSettings(cb: () => void): Promise<Off>;
  /** The tray wants a page: its name. */
  onOpenPage(cb: (page: string) => void): Promise<Off>;
  onNotify(cb: (t: Toast) => void): Promise<Off>;
  /** The notice window: what it shows changed. */
  onNotice(cb: (n: NoticeView) => void): Promise<Off>;
  /** The tray menu window: its state changed (`shown` false) or it is being shown (`shown` true). */
  onMenu(cb: (state: TrayMenuState, shown: boolean) => void): Promise<Off>;
}

const inTauri = (): boolean => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let chosen: Promise<Backend> | null = null;

function backend(): Promise<Backend> {
  if (chosen) return chosen;
  if (inTauri()) {
    chosen = (async () => {
      const { invoke } = await import("@tauri-apps/api/core");
      const { listen } = await import("@tauri-apps/api/event");
      const on =
        <T>(name: string) =>
        async (cb: (p: T) => void): Promise<Off> =>
          listen<T>(name, (e) => cb(e.payload));
      return {
        call: (cmd, args) => invoke(cmd, args ?? {}),
        onState: on<AppView>(STATE_EVENT),
        onJob: on<JobView | null>(JOB_EVENT),
        onUpdate: on<UpdateStatus>(UPDATE_EVENT),
        onOpenUpdate: async (cb) => listen(OPEN_UPDATE_EVENT, () => cb()),
        onOpenSettings: async (cb) => listen(OPEN_SETTINGS_EVENT, () => cb()),
        onOpenPage: on<string>(OPEN_PAGE_EVENT),
        onNotify: on<Toast>(NOTIFY_EVENT),
        onNotice: on<NoticeView>(TOAST_EVENT),
        onMenu: async (cb) => {
          const offs = await Promise.all([
            listen<TrayMenuState>(MENU_STATE_EVENT, (e) => cb(e.payload, false)),
            listen<TrayMenuState>(MENU_SHOWN_EVENT, (e) => cb(e.payload, true)),
          ]);
          return () => offs.forEach((off) => off());
        },
      } satisfies Backend;
    })();
  } else if (import.meta.env.DEV) {
    chosen = import("./mock").then((m) => m.createMock(window.location.search));
  } else {
    chosen = Promise.reject(new Error("The WinMint UI runs inside the WinMint app only"));
  }
  return chosen;
}

/** Run a command of the app. */
export async function call<T = unknown>(cmd: Command, args?: Record<string, unknown>): Promise<T> {
  return (await (await backend()).call(cmd, args)) as T;
}

export const onState = async (cb: (s: AppView) => void): Promise<Off> => (await backend()).onState(cb);
export const onJob = async (cb: (j: JobView | null) => void): Promise<Off> => (await backend()).onJob(cb);
export const onUpdate = async (cb: (u: UpdateStatus) => void): Promise<Off> => (await backend()).onUpdate(cb);
export const onOpenUpdate = async (cb: () => void): Promise<Off> => (await backend()).onOpenUpdate(cb);
export const onOpenSettings = async (cb: () => void): Promise<Off> => (await backend()).onOpenSettings(cb);
export const onOpenPage = async (cb: (page: string) => void): Promise<Off> => (await backend()).onOpenPage(cb);
export const onNotify = async (cb: (t: Toast) => void): Promise<Off> => (await backend()).onNotify(cb);
export const onNotice = async (cb: (n: NoticeView) => void): Promise<Off> => (await backend()).onNotice(cb);
export const onMenu = async (cb: (state: TrayMenuState, shown: boolean) => void): Promise<Off> => (await backend()).onMenu(cb);

/** The error key a failed command threw (the app throws dictionary keys as strings). */
export function errorKey(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}
