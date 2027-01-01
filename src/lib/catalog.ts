/**
 * What the pages offer to choose from: the jobs of the maintenance pages, the kinds of personal things a backup can
 * leave out, the apps that come with Windows, and programs people often want. Pure data; the words are in i18n.ts.
 */
import type { Care, Now, Pc } from "./api";
import type { Key } from "./i18n";

export type CarePage = "repair" | "update" | "security";

/** What a tile shows at its corner. */
export interface Mark {
  key: Key;
  tone: "ok" | "warn" | "";
}
export interface Tool {
  id: string;
  icon: string;
  title: Key;
  text: Key;
  button: Key;
  /** Works on another Windows of this computer too. */
  anyWindows?: boolean;
  /** A folder is asked for first (`pick_folder`'s purpose). */
  folder?: "drivers" | "scan" | "save";
  /** The job; `at` = the chosen Windows or folder. */
  care?: (at: string) => Care;
  /** Windows' own page instead of a job (`open_tool`). */
  opens?: string;
  /** Asked before it starts. */
  ask?: Key;
  /** What stands there while there is nothing to do: another text and Windows' own page. */
  instead?: (n: Now) => { text: Key; button: Key; opens: string } | null;
  mark?: (n: Now) => Mark | null;
  /** Not for this computer. */
  hidden?: (pc: Pc) => boolean;
}
export interface Group {
  title: Key;
  icon: string;
  tools: Tool[];
}

export const CARE: Record<CarePage, Group[]> = {
  repair: [
    {
      title: "groupHealth",
      icon: "shield",
      tools: [
        { id: "files", icon: "shield", title: "careFiles", text: "careFilesText", button: "careRun", anyWindows: true, care: (windows) => ({ do: "files", windows }) },
        { id: "disk", icon: "disk", title: "careDisk", text: "careDiskText", button: "careRun", anyWindows: true, care: (windows) => ({ do: "disk", windows }) },
        { id: "network", icon: "network", title: "careNetwork", text: "careNetworkText", button: "careReset", care: () => ({ do: "network" }), ask: "careNetworkAsk" },
      ],
    },
    {
      title: "groupBoot",
      icon: "power",
      tools: [
        { id: "bootLook", icon: "search", title: "careBootLook", text: "careBootLookText", button: "careRun", anyWindows: true, care: (windows) => ({ do: "bootLook", windows }) },
        { id: "boot", icon: "power", title: "careBoot", text: "careBootText", button: "careRepair", anyWindows: true, care: (windows) => ({ do: "boot", windows }), ask: "careBootAsk" },
        { id: "recovery", icon: "heart", title: "careRecovery", text: "careRecoveryText", button: "careTurnOn", care: () => ({ do: "recovery" }) },
      ],
    },
    {
      title: "groupRoom",
      icon: "undo",
      tools: [
        { id: "restorePoint", icon: "history", title: "carePoint", text: "carePointText", button: "careMake", care: () => ({ do: "restorePoint" }) },
        { id: "restore", icon: "undo", title: "careRestore", text: "careRestoreText", button: "open", opens: "restore" },
        { id: "cleanOld", icon: "eraser", title: "careClean", text: "careCleanText", button: "careTidy", care: () => ({ do: "cleanOld" }) },
      ],
    },
  ],
  update: [
    {
      title: "groupWindowsUpdate",
      icon: "update",
      tools: [
        { id: "pause", icon: "pause", title: "carePause", text: "carePauseText", button: "carePauseGo", mark: (n) => (n.pausedUntil ? { key: "markPaused", tone: "warn" } : n.updatesOff ? { key: "markOff", tone: "warn" } : null) },
        { id: "updateReset", icon: "refresh", title: "careUpdateReset", text: "careUpdateResetText", button: "careReset", care: () => ({ do: "updateReset" }) },
        { id: "updatePage", icon: "external", title: "careUpdatePage", text: "careUpdatePageText", button: "open", opens: "update" },
      ],
    },
    {
      title: "groupPrograms",
      icon: "app",
      tools: [
        { id: "programs", icon: "download", title: "carePrograms", text: "careProgramsText", button: "careUpdateGo", care: () => ({ do: "programs" }) },
        { id: "store", icon: "app", title: "careStore", text: "careStoreText", button: "careUpdateGo", care: () => ({ do: "store" }) },
      ],
    },
    {
      title: "groupDrivers",
      icon: "chip",
      tools: [
        { id: "driversSave", icon: "save", title: "careSave", text: "careSaveText", button: "careChooseSave", folder: "save", care: (folder) => ({ do: "driversSave", folder }) },
        { id: "driversAdd", icon: "chip", title: "careAdd", text: "careAddText", button: "careChooseAdd", folder: "drivers", care: (folder) => ({ do: "driversAdd", folder }) },
        { id: "devices", icon: "external", title: "careDevices", text: "careDevicesText", button: "open", opens: "devices" },
      ],
    },
  ],
  security: [
    {
      title: "groupDefender",
      icon: "shield",
      tools: [
        { id: "defenderOn", icon: "shield", title: "careDefender", text: "careDefenderText", button: "careTurnOn", care: () => ({ do: "defenderOn" }), instead: (n) => (n.defender ? { text: "careDefenderOnText", button: "careInWindows", opens: "defender" } : null), mark: (n) => (n.defender ? { key: "markOn", tone: "ok" } : { key: "markOff", tone: "warn" }) },
        { id: "scan", icon: "search", title: "careScan", text: "careScanText", button: "careChooseScan", folder: "scan", care: (folder) => ({ do: "scan", folder }) },
        { id: "security", icon: "external", title: "careSecurity", text: "careSecurityText", button: "open", opens: "security" },
      ],
    },
    {
      title: "groupPower",
      icon: "bolt",
      tools: [
        { id: "fastStart", icon: "bolt", title: "careFast", text: "careFastText", button: "careTurnOff", mark: (n) => (n.fastStart ? { key: "markOn", tone: "" } : { key: "markOff", tone: "" }) },
        { id: "battery", icon: "battery", title: "careBattery", text: "careBatteryText", button: "careChooseReport", folder: "save", care: (folder) => ({ do: "battery", file: `${folder.replace(/\\+$/, "")}\\battery-report.html` }), hidden: (pc) => !pc.now.battery },
      ],
    },
  ],
};

/** The kinds of personal things (traces.rs ALL, the same order). */
export const TRACES: { id: string; icon: string }[] = [
  { id: "wifi", icon: "wifi" },
  { id: "networks", icon: "network" },
  { id: "bluetooth", icon: "link" },
  { id: "history", icon: "clock" },
  { id: "browsers", icon: "globe" },
  { id: "passwords", icon: "key" },
  { id: "remote", icon: "monitor" },
  { id: "chats", icon: "chat" },
  { id: "ai", icon: "sparkle" },
  { id: "files", icon: "folder" },
  { id: "captures", icon: "camera" },
  { id: "temp", icon: "eraser" },
  { id: "logs", icon: "list" },
];
/** Nobody misses these: they stay out of every backup unless the user wants them in. */
export const WORTHLESS = ["temp", "logs"];

/** Apps that come with Windows, in groups a person can judge (clean.rs APPS). */
export const EXTRAS: { id: string; packages: string[] }[] = [
  { id: "games", packages: ["Microsoft.GamingApp", "Microsoft.Xbox.TCUI", "Microsoft.XboxGamingOverlay", "Microsoft.XboxIdentityProvider", "Microsoft.XboxSpeechToTextOverlay", "Microsoft.MicrosoftSolitaireCollection"] },
  { id: "news", packages: ["Microsoft.BingNews", "Microsoft.BingWeather", "Microsoft.BingSearch"] },
  { id: "teams", packages: ["MicrosoftTeams", "MSTeams", "Microsoft.SkypeApp", "Microsoft.People"] },
  { id: "office", packages: ["Microsoft.MicrosoftOfficeHub", "Microsoft.PowerAutomateDesktop", "Microsoft.Todos"] },
  { id: "mail", packages: ["Microsoft.OutlookForWindows", "microsoft.windowscommunicationsapps"] },
  { id: "copilot", packages: ["Microsoft.Copilot", "Microsoft.549981C3F5F10"] },
  { id: "media", packages: ["Clipchamp.Clipchamp", "Microsoft.ZuneMusic", "Microsoft.ZuneVideo", "Microsoft.MixedReality.Portal"] },
  { id: "phone", packages: ["Microsoft.YourPhone"] },
  { id: "help", packages: ["Microsoft.GetHelp", "Microsoft.Getstarted", "Microsoft.WindowsFeedbackHub", "Microsoft.WindowsMaps", "MicrosoftCorporationII.QuickAssist", "MicrosoftCorporationII.MicrosoftFamily"] },
  { id: "notes", packages: ["Microsoft.MicrosoftStickyNotes"] },
];

/** Programs that go in at the first sign-in: winget's ids. */
export const PROGRAMS: { id: string; name: string }[] = [
  { id: "Google.Chrome", name: "Google Chrome" },
  { id: "Mozilla.Firefox", name: "Firefox" },
  { id: "Brave.Brave", name: "Brave" },
  { id: "7zip.7zip", name: "7-Zip" },
  { id: "RARLab.WinRAR", name: "WinRAR" },
  { id: "VideoLAN.VLC", name: "VLC" },
  { id: "Notepad++.Notepad++", name: "Notepad++" },
  { id: "TheDocumentFoundation.LibreOffice", name: "LibreOffice" },
  { id: "Adobe.Acrobat.Reader.64-bit", name: "Acrobat Reader" },
  { id: "Telegram.TelegramDesktop", name: "Telegram" },
  { id: "Discord.Discord", name: "Discord" },
  { id: "Zoom.Zoom", name: "Zoom" },
  { id: "Spotify.Spotify", name: "Spotify" },
  { id: "Valve.Steam", name: "Steam" },
  { id: "qBittorrent.qBittorrent", name: "qBittorrent" },
  { id: "voidtools.Everything", name: "Everything" },
  { id: "Microsoft.PowerToys", name: "PowerToys" },
  { id: "Microsoft.VisualStudioCode", name: "VS Code" },
  { id: "Git.Git", name: "Git" },
  { id: "OBSProject.OBSStudio", name: "OBS Studio" },
];

/** Regions worth a place in the list; this computer's own always comes first. */
export const REGIONS = ["tr-TR", "az-Latn-AZ", "en-US", "en-GB", "de-DE", "de-AT", "fr-FR", "nl-NL", "es-ES", "it-IT", "pt-BR", "pl-PL", "ru-RU", "uk-UA", "ar-SA", "fa-IR", "bg-BG", "el-GR", "ro-RO", "sv-SE", "ja-JP", "ko-KR", "zh-CN"];
