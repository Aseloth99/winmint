/** The shapes the Rust app sends and takes (tests/ui.test.mjs holds both sides to each other). */
export type LangPref = "auto" | "tr" | "en";
export type ThemeMode = "system" | "dark" | "light";
export type Design = "neumorphic" | "glass";
export type Accent = "cyan" | "blue" | "teal" | "indigo" | "violet" | "rose" | "orange" | "red" | "green" | "yellow";

/** The settings under their names in config.json (appstate.rs KEYS). */
export interface Settings {
  language: LangPref;
  theme: ThemeMode;
  accent: Accent;
  design: Design;
  show_notifications: boolean;
  auto_update_check: boolean;
  auto_update_install: boolean;
  dismissed_notice: string;
  welcomed: boolean;
  /** What was chosen on the pages last time (asks.ts fills the gaps). */
  backup: Partial<BackupPrefs>;
  clean: Partial<CleanPrefs>;
}

export interface BackupPrefs {
  folder: string;
  file: string;
  make: "image" | "disc";
  add: boolean;
  small: boolean;
  check: boolean;
  recovery: boolean;
  leaveOut: string[];
}
export interface CleanPrefs {
  folder: string;
  file: string;
  region: string;
  timeZone: string;
  account: string;
  computer: string;
  oldComputer: boolean;
  privacy: boolean;
  noEncryption: boolean;
  /** Groups of apps that are taken out (catalog.ts EXTRAS). */
  without: string[];
  programs: string[];
  drivers: string[];
  check: boolean;
}

export interface Notice {
  id: string;
  text: string;
  url: string;
  level: string;
}

/** Everything the window shows but the job and the computer. */
export interface AppView {
  rev: number;
  version: string;
  lang: "tr" | "en";
  settings: Settings;
  autostart: boolean;
  /** Folders with backups. */
  places: string[];
  past: Past[];
  /** The installer for a disc is in this build. */
  canDisc: boolean;
  notice: Notice | null;
  dataDir: string;
}

// ---------------------------------------------------------------- this computer

export interface Drive {
  /** "C:" */
  letter: string;
  label: string;
  format: string;
  removable: boolean;
  free: number;
  size: number;
  windows: boolean;
  /** How much a backup of its Windows reads (0 without one). */
  read: number;
  disk: number | null;
}
/** What is on or off in this Windows (care.rs Now). */
export interface Now {
  pausedUntil: string | null;
  updatesOff: boolean;
  defender: boolean;
  tamper: boolean;
  fastStart: boolean;
  hibernate: boolean;
  restartPending: boolean;
  battery: boolean;
}
export interface Pc {
  model: string;
  name: string;
  windows: { name: string; release: string; build: string; eleven: boolean };
  /** The drive Windows runs from. */
  system: string;
  uefi: boolean;
  drives: Drive[];
  now: Now;
  people: string[];
  /** Folders right under C:\\ that are neither Windows' nor a program's. */
  folders: string[];
  region: string;
  timeZone: string;
  /** An earlier job was cut off and left something. */
  left: boolean;
}
export interface Part {
  number: number;
  kind: "boot" | "reserved" | "recovery" | "data" | "shared" | "other";
  size: number;
  drive: Omit<Drive, "read" | "disk"> | null;
}
export interface Disk {
  number: number;
  model: string;
  bus: string;
  size: number;
  parts: Part[];
  /** Known to hold nothing at all. (Without partitions, but not blank: nobody here can say what is on it.) */
  blank: boolean;
  ours: boolean;
  mark: string;
  /** Why it cannot be chosen, in words. */
  why: string | null;
}
/** A Ventoy drive (ventoy.rs Stick), and how the asked disc goes with it. */
export interface Stick extends Chosen {
  model: string;
  drive: Omit<Drive, "read" | "disk">;
  /** Missing while no disc is chosen. */
  fit?: "yes" | "replacing" | "no" | "fat" | "here" | "gone";
  /** How big the disc is. */
  need?: number;
  /** A file of the same name that is there already; `when` in milliseconds. */
  old?: { size: number; when: number } | null;
}
/** What a disk says of itself (health.rs). */
export interface Health {
  number: number;
  model: string;
  bus: string;
  size: number;
  letters: string[];
  state: "good" | "warn" | "bad" | "unknown";
  notes: { key: "failing" | "readOnly" | "unreliable" | "spare" | "worn" | "aging" | "errors" | "sectors" | "hot"; n: number; state: "warn" | "bad" }[];
  asleep: boolean;
  temp: number | null;
  /** Of its life, in per cent. */
  used: number | null;
  hours: number | null;
  written: number | null;
}
export interface Point {
  index: number;
  name: string;
  date: string;
  computer: string;
  windows: string;
  leftOut: string[];
  bytes: number;
  language: string;
  recovery: number;
  ours: boolean;
}
/** A backup file and the points in it. */
export interface Found {
  path: string;
  size: number;
  points: Point[];
  /** A disc that starts by itself, not a backup file. */
  disc: boolean;
}
export interface IsoInfo {
  path: string;
  windows: string;
  language: string;
  size: number;
}

// ---------------------------------------------------------------- jobs

export type Chosen = Pick<Disk, "number" | "mark">;
export type Care =
  | { do: "files" | "disk" | "bootLook" | "boot"; windows: string }
  | { do: "recovery" | "network" | "restorePoint" | "cleanOld" | "updateReset" | "programs" | "store" | "defenderOn" }
  | { do: "updatePause"; days: number }
  | { do: "driversSave" | "driversAdd" | "scan"; folder: string }
  | { do: "fastStart"; on: boolean }
  | { do: "battery"; file: string };
export interface BackupAsk {
  source: string;
  folder: string;
  file: string;
  make: "image" | "disc";
  add: boolean;
  name: string;
  small: boolean;
  check: boolean;
  recovery: boolean;
  leaveOut: string[];
  setup: string | null;
}
export interface CleanAsk {
  iso: string;
  folder: string;
  file: string;
  region: string;
  timeZone: string;
  account: string | null;
  computer: string | null;
  oldComputer: boolean;
  privacy: boolean;
  noEncryption: boolean;
  without: string[];
  programs: string[];
  drivers: string[];
  check: boolean;
}
export type Request =
  | { job: "backup"; ask: BackupAsk }
  | { job: "clean"; ask: CleanAsk }
  | { job: "deploy"; ask: { image: string; index: number; disk: Chosen; computer: string | null; drivers: string[]; check: boolean } }
  | { job: "usb"; ask: { iso: string; disk: Chosen } }
  | { job: "ventoy"; ask: { iso: string; stick: Chosen; same: "ask" | "replace" | "replaceFirst" | "both" } }
  | { job: "peek"; ask: { image: string; index: number } }
  | { job: "care"; ask: Care }
  | { job: "tidy" };
export type JobKind = Request["job"];

export type StepState = "waiting" | "running" | "done" | "warned" | "failed";
export type Ended = "done" | "warned" | "failed" | "stopped";
export interface StepView {
  name: string;
  state: StepState;
  note: string;
}
export interface JobView {
  id: number;
  job: JobKind;
  title: string;
  steps: StepView[];
  percent: number;
  asking: boolean;
  running: boolean;
  stopping: boolean;
  how: Ended | null;
  text: string;
  path: string | null;
  ready: string | null;
  ms: number;
}
export interface Past {
  when: string;
  job: JobKind;
  title: string;
  how: Ended;
  text: string;
  path: string | null;
  ms: number;
  log: string;
}

// ---------------------------------------------------------------- the frame: notices, tray, update

export interface Toast {
  seq: number;
  kind: "info" | "success" | "warn" | "error";
  key: string;
  arg: string;
  action: string;
  path: string;
  ms: number;
}
export interface NoticeView {
  toast: Toast | null;
  theme: ThemeMode;
  style: Design;
  lang: LangPref;
  accent: Accent;
}
/** What the tray menu shows: "wm://menu-state" while it may be open, "wm://menu-shown" when it has just appeared. */
export interface TrayMenuState {
  windowVisible: boolean;
  active: number | null;
  offer: string | null;
  theme: ThemeMode;
  style: Design;
  lang: LangPref;
  accent: Accent;
}

// ---------------------------------------------------------------- updates (updatestate.rs, the family's shape)

export interface UpdateOffer {
  version: string;
  /** Plain text as the server wrote it; may hold several versions as "version\nnote" blocks (updates.ts splitNotes). */
  notes: string;
  size: number | null;
  /** The server wants it installed (never while files are being made smaller). */
  mandatory: boolean;
}

export type UpdatePhaseState = "idle" | "downloading" | "ready" | "installing" | "failed";

export interface UpdateStatus {
  current: string;
  offer: UpdateOffer | null;
  phase: { state: UpdatePhaseState; error?: string };
  done: number;
  total: number;
  /** "session" = a job is on; "window" = the window is open (automatic install). */
  waitingFor: "" | "session" | "window";
  updatedFrom: string;
  dev: boolean;
}
