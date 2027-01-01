/**
 * The app's answers without the app: for `npm run dev` in a browser and for screenshots. The scene comes from the URL
 * (?view=backup&scene=run&theme=dark&design=glass&lang=en…). Never part of a production build (backend.ts). The
 * computer in it does not exist.
 */
import type { AppView, Disk, Drive, Found, JobView, Pc, Request, Settings, StepView, Toast, UpdateStatus } from "./api";
import type { Backend } from "./backend";
import { menuStateFrom } from "./traymenu";

const OPENED = Date.now();
const GB = 1024 ** 3;
const MB = 1024 ** 2;
export const UPDATE_SCENES = ["none", "offer", "mandatory", "downloading", "ready", "installing", "failed", "updated"] as const;
type UpdateScene = (typeof UPDATE_SCENES)[number];
const NOTES = ["1.1.0", "- Yedekler daha hızlı alınıyor.", "- Yedeğin içinden tek dosya almak kolaylaştı.", "", "1.0.1", "- Küçük düzeltmeler."].join("\n");
type Scene = "" | "first" | "run" | "asking" | "done" | "warned" | "failed" | "peek" | "trouble" | "welcome" | "noDisks";

const settings = (q: URLSearchParams): Settings => ({
  language: (q.get("lang") as Settings["language"]) ?? "tr",
  theme: (q.get("theme") as Settings["theme"]) ?? "light",
  accent: (q.get("accent") as Settings["accent"]) ?? "green",
  design: (q.get("design") as Settings["design"]) ?? "neumorphic",
  show_notifications: true,
  auto_update_check: true,
  auto_update_install: true,
  dismissed_notice: "",
  welcomed: q.get("scene") !== "welcome",
  backup: { folder: "D:\\Yedekler", file: "Zeytin-14", ...(q.get("own") !== null ? { leaveOut: ["temp", "logs", "history", "captures", "wifi"] } : {}), ...(q.get("disc") !== null ? { make: "disc" as const } : {}) },
  clean: { account: "Deniz", without: ["games", "news", "office"], programs: ["Mozilla.Firefox", "7zip.7zip", "VideoLAN.VLC"], folder: "D:\\Yedekler" },
});

/** The update status of a scene; `busy` = a job is running (what a downloaded update then waits for). */
export function updateState(scene: UpdateScene, busy: boolean): UpdateStatus {
  const u: UpdateStatus = { current: "1.0.0", offer: { version: "1.1.0", notes: NOTES, size: 11 * MB, mandatory: scene === "mandatory" }, phase: { state: "idle" }, done: 0, total: 0, waitingFor: "", updatedFrom: "", dev: false };
  if (scene === "none") u.offer = null;
  if (scene === "updated") Object.assign(u, { offer: null, current: "1.1.0", updatedFrom: "1.0.0" });
  if (scene === "downloading") Object.assign(u, { phase: { state: "downloading" }, done: 4 * MB, total: 11 * MB, waitingFor: busy ? "session" : "" });
  if (scene === "ready") Object.assign(u, { phase: { state: "ready" }, waitingFor: busy ? "session" : "window" });
  if (scene === "installing") u.phase = { state: "installing" };
  if (scene === "failed") u.phase = { state: "failed", error: "checksum" };
  return u;
}

export function createMock(search: string): Backend {
  const q = new URLSearchParams(search);
  const scene = (q.get("scene") ?? "") as Scene;
  const en = q.get("lang") === "en";
  const say = (tr: string, english: string) => (en ? english : tr);
  const at = (daysAgo: number, clock: string) => {
    const d = new Date(Date.now() - daysAgo * 86_400_000);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}T${clock}:00`;
  };
  let st = settings(q);
  let stateCb: (s: AppView) => void = () => {};
  let jobCb: (j: JobView | null) => void = () => {};
  let notifyCb: (t: Toast) => void = () => {};
  let places = ["D:\\Yedekler"];

  const drive = (letter: string, label: string, size: number, free: number, more: Partial<Drive> = {}): Drive => ({ letter, label, format: "NTFS", removable: false, free: free * GB, size: size * GB, windows: false, read: 0, disk: 0, ...more });
  const trouble = scene === "trouble";
  const pc: Pc = {
    model: "Zeytin 14 Pro",
    name: "ZEYTIN-14",
    windows: { name: "Windows 11 Pro", release: "25H2", build: "26200.7462", eleven: true },
    system: "C:",
    uefi: true,
    drives: [drive("C:", "Windows", 475, trouble ? 6.2 : 212, { windows: true, read: 118 * GB }), drive("D:", say("Arşiv", "Archive"), 1863, 1104, { disk: 1 })],
    now: { pausedUntil: trouble ? at(-21, "09:00") : null, updatesOff: false, defender: !trouble, tamper: true, fastStart: true, hibernate: true, restartPending: trouble, battery: true },
    people: ["Deniz"],
    folders: ["Oyunlar", "Projeler"],
    region: "tr-TR",
    timeZone: "Turkey Standard Time",
    left: trouble,
  };
  const point = (index: number, name: string, daysAgo: number, clock: string, bytes: number, leftOut = ["temp", "logs"]) => ({ index, name, date: at(daysAgo, clock), computer: "Zeytin 14 Pro", windows: "Windows 11 Pro 25H2 (26200.7462)", leftOut, bytes: bytes * GB, language: "tr-TR", recovery: 2, ours: true });
  const found: Found[] =
    scene === "first"
      ? []
      : [
          { path: "D:\\Yedekler\\Zeytin-14.wim", size: 64.2 * GB, points: [point(1, say("Kurulumdan sonra", "After setting up"), 64, "10:12", 71), point(3, say("Proje tesliminden önce", "Before the hand-in"), 23, "21:40", 104), point(5, say("Büyük güncellemeden önce", "Before the big update"), 2, "18:05", 112)], disc: false },
          { path: "D:\\Yedekler\\Paylasim.wim", size: 19.6 * GB, points: [point(1, say("Kişisel veri olmadan", "Without personal things"), 12, "14:30", 38, ["wifi", "networks", "bluetooth", "history", "browsers", "passwords", "remote", "chats", "ai", "files", "captures", "temp", "logs"])], disc: false },
          { path: "D:\\Yedekler\\Kurtarma.iso", size: 34.9 * GB, points: [point(1, say("Taşınmadan önce", "Before the move"), 41, "09:20", 68)], disc: true },
        ];
  const disks = (usb: boolean): Disk[] =>
    scene === "noDisks"
      ? []
      : usb
        ? [
            { number: 3, model: "SanDisk Ultra USB 3.0", bus: "USB", size: 57.3 * GB, mark: "u3", blank: false, ours: false, why: null, parts: [{ number: 1, kind: "data", size: 57.3 * GB, drive: { letter: "E:", label: say("FOTOĞRAF", "PHOTOS"), format: "exFAT", removable: true, free: 31 * GB, size: 57.3 * GB, windows: false } }] },
            { number: 4, model: "Kingston DataTraveler", bus: "USB", size: 14.4 * GB, mark: "u4", blank: false, ours: false, why: say("Bu bellek küçük: en az 24 GB gerekiyor.", "This drive is too small: at least 24 GB needed."), parts: [] },
          ]
        : [
            { number: 2, model: "Samsung SSD 990 PRO 1TB", bus: "NVMe", size: 931 * GB, mark: "n2", blank: false, ours: false, why: null, parts: [] },
            { number: 1, model: "WDC WD20EZBX", bus: "SATA", size: 1863 * GB, mark: "s1", blank: false, ours: false, why: say("Yedek bu diskin içinde duruyor.", "The backup lies on this very disk."), parts: [{ number: 1, kind: "data", size: 1863 * GB, drive: { letter: "D:", label: say("Arşiv", "Archive"), format: "NTFS", removable: false, free: 1104 * GB, size: 1863 * GB, windows: false } }] },
            {
              number: 0, model: "Micron 2450 512GB", bus: "NVMe", size: 476 * GB, mark: "n0", blank: false, ours: true, why: say("Windows bu diskten çalışıyor.", "Windows runs from this disk."),
              parts: [
                { number: 1, kind: "boot", size: 0.1 * GB, drive: null },
                { number: 3, kind: "data", size: 475 * GB, drive: { letter: "C:", label: "Windows", format: "NTFS", removable: false, free: 212 * GB, size: 475 * GB, windows: true } },
                { number: 4, kind: "recovery", size: 0.8 * GB, drive: null },
              ],
            },
          ];

  const past: AppView["past"] =
    scene === "first"
      ? []
      : [
          { when: at(2, "18:05"), job: "backup", title: say("Yedek alma", "Backup"), how: "done", text: "", path: "D:\\Yedekler\\Zeytin-14.wim", ms: 1_340_000, log: "a.txt" },
          { when: at(5, "11:22"), job: "care", title: say("Sistem dosyaları", "System files"), how: "warned", text: say("3 bozuk dosya onarıldı.", "3 damaged files were repaired."), path: null, ms: 910_000, log: "b.txt" },
          { when: at(9, "16:48"), job: "clean", title: say("Temiz ISO", "Clean ISO"), how: "done", text: "", path: "D:\\Yedekler\\Windows-WinMint.iso", ms: 402_000, log: "c.txt" },
          { when: at(12, "14:30"), job: "backup", title: say("Yedek alma", "Backup"), how: "done", text: "", path: "D:\\Yedekler\\Paylasim.wim", ms: 960_000, log: "d.txt" },
        ];

  const names = () => [say("Hazırlık", "Getting ready"), say("Windows'un o anki görüntüsü", "A picture of Windows as it is"), say("Dosyaları toplama", "Gathering the files"), say("Denetleme", "Checking"), say("Toparlama", "Tidying up")];
  const steps = (now: number, how: StepView["state"] = "running"): StepView[] =>
    names().map((name, i) => ({ name, state: i < now ? "done" : i === now ? how : "waiting", note: i === 1 && i < now ? say("Açık dosyalar da olduğu gibi alınır", "Open files are taken as they are, too") : i === now && how === "running" ? "C:\\Program Files\\Common Files\\microsoft shared" : "" }));
  const base: JobView = { id: 1, job: "backup", title: say("Yedek alma", "Backup"), steps: [], percent: 0, asking: false, running: true, stopping: false, how: null, text: "", path: null, ready: null, ms: 0 };
  const JOBS: Partial<Record<Scene, JobView>> = {
    run: { ...base, steps: steps(2), percent: 46, ms: 512_000 },
    asking: { ...base, asking: true },
    done: { ...base, ...(q.get("disc") !== null ? { title: say("Hazır Windows ISO'su", "Ready-Made Windows ISO") } : {}), steps: steps(5), percent: 100, running: false, how: "done", ms: 1_340_000, path: q.get("disc") !== null ? "D:\\Yedekler\\Zeytin-14.iso" : "D:\\Yedekler\\Zeytin-14.wim", text: say(`Zeytin-14.${q.get("disc") !== null ? "iso" : "wim"} hazır: 64,2 GB. Sağlam olduğu geri okunarak denetlendi.`, `Zeytin-14.${q.get("disc") !== null ? "iso" : "wim"} is ready: 64.2 GB. It was read back and is sound.`) },
    warned: { ...base, job: "care", title: say("Sistem dosyaları", "System files"), steps: steps(5).map((s, i) => (i === 3 ? { ...s, state: "warned", note: say("3 bozuk dosya onarıldı.", "3 damaged files were repaired.") } : s)), percent: 100, running: false, how: "warned", ms: 910_000, text: say("Windows'ta bozuk dosyalar vardı, hepsi onarıldı.", "Windows had damaged files; all were repaired.") },
    failed: { ...base, steps: steps(2, "failed"), percent: 61, running: false, how: "failed", ms: 700_000, text: say("Yedek diske yazılamadı: D: diskinde yer kalmadı. Yarım kalan dosya silindi.", "The backup could not be written: drive D: is full. The unfinished file was removed.") },
    peek: { ...base, job: "peek", title: say("Yedeğin içine bakma", "Looking into a backup"), steps: [{ name: say("Yedeği açma", "Opening the backup"), state: "done", note: "" }, { name: say("Yedek açık", "The backup is open"), state: "running", note: say("İstediğiniz dosyayı kopyalayıp başka bir yere yapıştırın. Bu klasörde kaydettikleriniz yedeğe geçmez, kapatınca silinir.", "Copy the files you want to another place. Whatever you save in this folder does not go into the backup and is deleted when you close it.") }], percent: 100, ready: "C:\\WinMint_Work\\yedek", ms: 42_000 },
  };
  let job: JobView | null = JOBS[scene] ?? null;
  let ticking: ReturnType<typeof setInterval> | null = null;
  const LINES = ["10:12:04  Windows 11 Pro 25H2 (26200.7462)", "10:12:05  C: → D:\\Yedekler\\Zeytin-14.wim", "10:12:06  VSS: {7d1c…}", "10:12:31  \\Users: 48.112 dosya", "10:14:02  \\Program Files: 21.870 dosya"];

  function run(r: Request) {
    job = { ...base, id: (job?.id ?? 0) + 1, job: r.job, asking: true };
    jobCb(job);
    setTimeout(() => {
      let p = 0;
      ticking = setInterval(() => {
        p = Math.min(100, p + 1.4);
        const how = p >= 100 ? ("done" as const) : null;
        job = { ...job!, asking: false, percent: p, ms: job!.ms + 200, steps: steps(how ? 5 : Math.floor(p / 21)), running: !how, how, path: how ? "D:\\Yedekler\\Zeytin-14.wim" : null };
        jobCb(job);
        if (how && ticking) clearInterval(ticking);
      }, 200);
    }, 900);
  }

  const view = (): AppView => ({ rev: 1, version: "1.0.0", lang: st.language === "en" ? "en" : "tr", settings: { ...st }, autostart: false, places, past, canDisc: true, notice: null, dataDir: "C:\\Users\\Deniz\\AppData\\Roaming\\WinMint" });
  const wanted = q.get("update") ?? "none";
  let update = updateState((UPDATE_SCENES as readonly string[]).includes(wanted) ? (wanted as UpdateScene) : "none", scene === "run" || q.get("busy") === "1");

  const off = async () => () => {};
  return {
    call: async (cmd, a = {}) => {
      switch (cmd) {
        case "get_state":
          return view();
        case "set_settings":
          st = { ...st, ...(a.values as Partial<Settings>) };
          stateCb(view());
          return null;
        case "pc":
          return pc;
        case "backups":
          return found;
        case "disks":
          return disks(!!a.usb);
        case "sticks": {
          if (q.get("ventoy") === null) return [];
          const way = q.get("ventoy");
          const fit = way === "no" ? "no" : way === "first" ? "replacing" : way === "here" ? "here" : way === "gone" ? "gone" : "yes";
          const old = way === "same" || way === "first" ? { size: 31.2 * GB, when: OPENED - 23 * 86_400_000 } : null;
          const s = { number: 3, mark: "u3", model: "SanDisk Ultra USB 3.0", drive: { letter: "E:", label: "Ventoy", format: "exFAT", removable: true, free: (way === "no" ? 8 : 71) * GB, size: 114 * GB, windows: false } };
          return [a.iso ? { ...s, fit, need: 34.9 * GB, old } : s];
        }
        case "disk_health": {
          const h = { number: 0, model: "Micron 2450 512GB", bus: "NVMe", size: 476 * GB, letters: ["C:"], state: "good", notes: [], asleep: false, temp: 41, used: 6, hours: 3120, written: 18.4e12 };
          const hdd = { ...h, number: 1, model: "WDC WD20EZBX", bus: "SATA", size: 1863 * GB, letters: ["D:"], temp: 34, used: null, hours: 21_400, written: null };
          if (q.get("health") === "bad") return [{ ...h, state: "warn", used: 103, temp: 71, notes: [{ key: "worn", n: 103, state: "warn" }, { key: "errors", n: 1204, state: "warn" }] }, { ...hdd, state: "bad", notes: [{ key: "failing", n: 0, state: "bad" }, { key: "sectors", n: 16, state: "warn" }] }];
          if (q.get("health") === "system") return [{ ...h, state: "bad", notes: [{ key: "readOnly", n: 0, state: "bad" }] }, hdd];
          if (q.get("health") === "none") return [];
          return [h, { ...hdd, asleep: q.get("health") === "asleep" }];
        }
        case "guess":
          return [(a.filesOut ? 21 : 52) * GB, (a.filesOut ? 29 : 71) * GB];
        case "look_into_iso":
          return { path: a.path, windows: "Windows 11 Pro 25H2", language: "tr-TR", size: 5.8 * GB };
        case "time_zones":
          return [["GTB Standard Time", "(UTC+02:00) Atina, Bükreş", 120], ["Turkey Standard Time", "(UTC+03:00) İstanbul", 180], ["W. Europe Standard Time", "(UTC+01:00) Amsterdam, Berlin, Viyana", 60]];
        case "pick_folder":
          return "D:\\Yedekler";
        case "pick_file":
          return a.kind === "iso" ? "D:\\ISO\\Win11_25H2_Turkish_x64.iso" : null;
        case "job":
          return job;
        case "job_lines":
          return [Math.min(a.since as number, LINES.length), LINES.slice(a.since as number)];
        case "start":
          run(a.request as Request);
          return null;
        case "on_battery":
          return trouble;
        case "read_log":
          return LINES.join("\r\n");
        case "stop_job":
          if (ticking) clearInterval(ticking);
          if (job) job = { ...job, running: false, how: "stopped", ready: null };
          jobCb(job);
          return null;
        case "close_job":
          job = null;
          jobCb(job);
          return null;
        case "forget_place":
          places = [];
          stateCb(view());
          return null;
        case "get_update":
          return update;
        case "check_update_now":
          return update.offer ? `offer:${update.offer.version}` : "up_to_date";
        case "start_update":
          if (!update.offer) throw "no_offer";
          return void (update = updateState("downloading", false));
        case "install_update_now":
          if (update.phase.state !== "ready") return false;
          update = updateState("installing", false);
          return true;
        case "decline_update":
          return update.offer !== null;
        case "notice_state":
          return { toast: { seq: 1, kind: "success", key: "job_done", arg: say("Yedek alma", "Backup"), action: "folder", path: "D:\\Yedekler", ms: 600_000 }, theme: st.theme, style: st.design, lang: st.language, accent: st.accent };
        case "tray_menu_state":
          return menuStateFrom(view(), q.get("window") !== "hidden", update.offer?.version ?? null, scene === "run" ? 46 : null);
        default:
          return null;
      }
    },
    onState: async (cb) => ((stateCb = cb), () => {}),
    onJob: async (cb) => ((jobCb = cb), () => {}),
    onUpdate: off,
    onOpenUpdate: off,
    onOpenSettings: off,
    onOpenPage: off,
    onNotify: async (cb) => {
      notifyCb = cb;
      const key = q.get("toast");
      if (key) setTimeout(() => notifyCb({ seq: 1, kind: (q.get("kind") as Toast["kind"]) ?? "success", key, arg: q.get("arg") ?? "", action: q.get("action") ?? "", path: "", ms: 60_000 }), 400);
      return () => {};
    },
    onNotice: off,
    onMenu: off,
  };
}
