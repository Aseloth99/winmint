import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { lib, read, sentEvents, shared } from "./load.mjs";

const { dict, isKey, fill, t } = await lib("i18n");
const { notice } = await lib("notice");
const backend = await lib("backend");
const fmt = await lib("format");
const prefs = await lib("prefs");
const asks = await lib("asks");
const catalog = await lib("catalog");
const mock = await lib("mock");

const rustFiles = (dir) =>
  readdirSync(new URL(`../${dir}`, import.meta.url))
    .filter((f) => f.endsWith(".rs"))
    .map((f) => [`${dir}/${f}`, read(`${dir}/${f}`)]);
const app = rustFiles("src-tauri/src");
const core = (name) => read(`crates/wm-core/src/${name}.rs`);
const code = (src) => src.split("#[cfg(test)]")[0];
const dir = (d, end = /\.(svelte|ts)$/) => readdirSync(new URL(`../${d}`, import.meta.url)).filter((f) => end.test(f)).map((f) => `${d}/${f}`);
const PAGES = ["src/routes/+page.svelte", "src/routes/toast/+page.svelte", "src/routes/menu/+page.svelte"];

// ---------------------------------------------------------------- the two sides of the bridge

test("the page offers exactly the commands lib.rs registers", () => {
  const src = read("src-tauri/src/lib.rs");
  const from = src.indexOf("generate_handler![");
  const block = src.slice(from, src.indexOf("])", from));
  const registered = [...block.matchAll(/(?:commands::)?(\w+),?\s*$/gm)].map((m) => m[1]).filter((n) => n !== "generate_handler");
  assert.deepEqual([...backend.COMMANDS].sort(), registered.sort());
});

test("the arguments the page passes are the ones the commands take", () => {
  // cli.rs has commands of its own with the same names
  const rust = [...app.filter(([f]) => /\/(commands|lib|tray)\.rs$/.test(f)).map(([, s]) => s), shared("app-shell/src/tray.rs"), shared("app-shell/src/window.rs"), shared("app-shell/src/update.rs")].join("\n");
  const camel = (s) => s.replace(/_(\w)/g, (_, c) => c.toUpperCase());
  const calls = [];
  for (const file of [...dir("src/lib").filter((f) => !f.endsWith("mock.ts")), ...PAGES]) {
    for (const m of read(file).matchAll(/(?:call|cmd)(?:<[^(]*>)?\("(\w+)", \{ ?((?:[^{}]|\{[^{}]*\})*?) ?\}\)/g)) {
      let depth = 0;
      const args = [...m[2]].reduce((out, c) => {
        if ("([{".includes(c)) depth++;
        if (")]}".includes(c)) depth--;
        if (c === "," && !depth) out.push("");
        else out[out.length - 1] += c;
        return out;
      }, [""]);
      calls.push([file, m[1], args.map((a) => a.trim().split(":")[0].trim()).filter(Boolean)]);
    }
  }
  assert.ok(calls.length > 25, `found ${calls.length}`);
  for (const [file, cmd, args] of calls) {
    const sig = rust.match(new RegExp(`#\\[tauri::command[^\\]]*\\]\\s*(?:pub )?(?:async )?fn ${cmd}(?:<[^(]*>)?\\(([^)]*)\\)`));
    assert.ok(sig, `${cmd} exists`);
    const takes = [...sig[1].matchAll(/(\w+): /g)].map((m) => camel(m[1])).filter((n) => !["app", "state", "window"].includes(n));
    assert.deepEqual([...args].sort(), takes.sort(), `${file}: ${cmd}`);
  }
});

test("the events the page listens to are the ones Rust sends", () => {
  const sent = sentEvents("wm");
  for (const name of Object.keys(backend).filter((k) => k.endsWith("_EVENT"))) assert.ok(sent.has(backend[name]), `${name} = ${backend[name]} is sent by Rust`);
});

/** Field names of a TypeScript interface. */
function tsFields(name) {
  const m = read("src/lib/api.ts").match(new RegExp(`export interface ${name} \\{([\\s\\S]*?)\\n\\}`));
  assert.ok(m, `api.ts: interface ${name}`);
  return [...m[1].matchAll(/^ {2}(\w+)\??:/gm)].map((x) => x[1]).sort();
}
function rustFields(rel, name) {
  const m = (rel.startsWith("app-shell/") ? shared : read)(rel).match(new RegExp(`pub struct ${name}(?:<[^>]*>)? \\{([\\s\\S]*?)\\n\\}`));
  assert.ok(m, `${rel}: struct ${name}`);
  return [...m[1].replace(/\/\/.*$/gm, "").matchAll(/pub (\w+):/g)].map((x) => x[1].replace(/_(\w)/g, (_, c) => c.toUpperCase())).sort();
}

test("the job, the computer and the settings have the same fields on both sides", () => {
  const c = "crates/wm-core/src/";
  for (const [ts, rel, name] of [["JobView", "src-tauri/src/jobs.rs", "View"], ["StepView", "src-tauri/src/jobs.rs", "StepView"], ["Past", "src-tauri/src/jobs.rs", "Past"], ["Point", `${c}points.rs`, "Point"], ["Found", `${c}points.rs`, "Found"], ["Now", `${c}care.rs`, "Now"], ["BackupAsk", `${c}backup.rs`, "Ask"], ["CleanAsk", `${c}clean.rs`, "Ask"]]) {
    assert.deepEqual(tsFields(ts), rustFields(rel, name), ts);
  }
  assert.deepEqual([...tsFields("Part"), "id", "start"].sort(), rustFields(`${c}disks.rs`, "Part"), "Part (its id and its start stay in Rust)");
  assert.deepEqual([...tsFields("Disk"), "signature"].sort(), [...rustFields(`${c}disks.rs`, "Disk"), "why"].sort(), "Disk (and why it cannot be chosen; its signature stays in Rust)");
  assert.deepEqual(tsFields("Drive"), [...rustFields(`${c}machine.rs`, "Drive"), "disk", "read"].sort(), "Drive (and what pc.rs adds)");
  const state = read("src-tauri/src/appstate.rs");
  const at = state.indexOf("pub const KEYS");
  const keys = [...state.slice(at, state.indexOf("];", at)).matchAll(/"(\w+)"/g)].map((m) => m[1]);
  assert.deepEqual(tsFields("Settings"), keys.sort());
  const accents = [...state.match(/ACCENTS: \[&str; \d+\] = \[([^\]]*)\]/)[1].matchAll(/"(\w+)"/g)].map((m) => m[1]);
  assert.deepEqual([...prefs.ACCENT_ORDER], accents);
});

test("what pc.rs says about the computer is what the page knows", () => {
  const src = read("src-tauri/src/pc.rs");
  const at = src.indexOf("json!({", src.indexOf("pub fn pc()"));
  const keys = [...src.slice(at, src.indexOf("\n    })", at)).matchAll(/^ {8}"(\w+)":/gm)].map((m) => m[1]);
  assert.deepEqual(tsFields("Pc"), keys.sort());
});

test("the mock answers with the shapes the app sends", async () => {
  const m = mock.createMock("?lang=tr&scene=run");
  const s = await m.call("get_state");
  assert.deepEqual(Object.keys(s).sort(), tsFields("AppView"));
  assert.deepEqual(Object.keys(s.settings).sort(), tsFields("Settings"));
  assert.deepEqual(Object.keys(s.past[0]).sort(), tsFields("Past"));
  const pc = await m.call("pc");
  assert.deepEqual(Object.keys(pc).sort(), tsFields("Pc"));
  assert.deepEqual(Object.keys(pc.drives[0]).sort(), tsFields("Drive"));
  assert.deepEqual(Object.keys(pc.now).sort(), tsFields("Now"));
  assert.deepEqual(Object.keys(await m.call("job")).sort(), tsFields("JobView"));
  const [d] = await m.call("disks", { usb: false });
  assert.deepEqual(Object.keys(d).sort(), tsFields("Disk"));
  const [f] = await m.call("backups");
  assert.deepEqual(Object.keys(f.points[0]).sort(), tsFields("Point"));
});

test("a Ventoy drive and a disk's health come as the core sends them, and every note has its words", async () => {
  const [h] = await mock.createMock("").call("disk_health");
  assert.deepEqual(Object.keys(h).sort(), tsFields("Health"));
  const [s] = await mock.createMock("ventoy=same").call("sticks", { iso: "D:\\a.iso" });
  assert.deepEqual(Object.keys(s).sort(), ["drive", "fit", "mark", "model", "need", "number", "old"]);
  assert.ok(s.old.size > 0 && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d$/.test(fmt.localTime(s.old.when)));
  const src = code(core("health"));
  const keys = new Set([...src.matchAll(/(?:key: |, )"([a-zA-Z]+)"(?:, n:|, \d|, used|, spare|, count)/g)].map((m) => m[1]));
  assert.ok(keys.size >= 9, [...keys].join());
  for (const k of keys) for (const lang of ["tr", "en"]) assert.ok(isKey(`health_${k}`) && t(lang, `health_${k}`), `${k} ${lang}`);
  const fits = code(core("ventoy")).match(/pub enum Fit \{([^}]+)\}/)[1].match(/^\s+([A-Z]\w+),/gm).map((x) => x.trim().slice(0, -1).toLowerCase());
  for (const f of fits) assert.ok(read("src/lib/api.ts").match(/fit\?: ([^;]+);/)[1].includes(`"${f}"`), f);
});

test("backups are looked for in the folder that is proposed for them, in both languages", () => {
  const src = read("src-tauri/src/jobs.rs");
  const own = [...src.match(/const OWN_FOLDERS[^=]*= \[([^\]]+)\]/)[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  for (const lang of ["tr", "en"]) assert.ok(own.includes(`WinMint ${t(lang, "folderBackups")}`), lang);
});

test("the catalogue is the core's", () => {
  const list = (src, name) => {
    const at = src.indexOf(`pub const ${name}`);
    return [...src.slice(at, src.indexOf("];", at)).matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  };
  assert.deepEqual(catalog.TRACES.map((x) => x.id), list(core("traces"), "ALL"));
  assert.deepEqual(catalog.EXTRAS.flatMap((e) => e.packages).sort(), list(core("clean"), "APPS").sort());
  // the jobs of care: every one has its tile, and no tile asks for one that does not exist
  const src = core("care");
  const at = src.indexOf("pub enum Care");
  const known = [...src.slice(at, src.indexOf("\n}", at)).matchAll(/^ {4}([A-Z]\w+)(?:,| \{)/gm)].map((m) => m[1][0].toLowerCase() + m[1].slice(1));
  const tiles = Object.values(catalog.CARE).flat().flatMap((g) => g.tools);
  const asked = tiles.filter((x) => x.care).map((x) => x.care("C:").do);
  assert.deepEqual([...asked, "updatePause", "fastStart"].sort(), known.sort());
  // what a tile opens is on the list of what may be opened
  const pc = read("src-tauri/src/pc.rs");
  for (const x of tiles) if (x.opens) assert.ok(pc.includes(`"${x.opens}" =>`), x.opens);
});

// ---------------------------------------------------------------- the dictionary

test("English and Turkish have the same keys, none empty, and the same {placeholders}", () => {
  assert.deepEqual(Object.keys(dict.tr).sort(), Object.keys(dict.en).sort());
  const holes = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
  for (const k of Object.keys(dict.en)) {
    assert.ok(dict.en[k].trim() && dict.tr[k].trim(), `${k} has text`);
    assert.deepEqual(holes(dict.tr[k]), holes(dict.en[k]), `${k}: same placeholders`);
  }
});

test("every key the app sends to the page has a sentence in both languages", () => {
  const sent = new Set();
  for (const [file, src] of app) {
    if (/updater|updatestate|cli|tektik/.test(file)) continue;
    const body = code(src);
    for (const re of [/\bErr\("([a-z_]+)"(?:\.into\(\)|\.to_string\(\)|\))/g, /\bok_or(?:_else)?\((?:\|\| ?)?"([a-z_]+)"\)/g, /\bmap_err\(\|_\| "([a-z_]+)"(?:\.into\(\)|\.to_string\(\))?\)/g, /\bnotify(?:_path)?\([^,]+, "\w+", "([a-z_]+)"/g, /\("(?:info|success|warn|error)", "([a-z_]+)"\)/g, /&'static str = "([a-z]+_[a-z_]+)"/g]) {
      for (const m of body.matchAll(re)) sent.add(`${m[1]}\t${file}`);
    }
  }
  const missing = [...sent].filter((s) => !isKey(s.split("\t")[0]));
  assert.deepEqual(missing, []);
  assert.ok(sent.size > 9, `found ${sent.size}`);
});

test("every key the page itself uses exists (a dynamic one too)", () => {
  for (const a of prefs.ACCENT_ORDER) assert.ok(isKey(`accent_${a}`), a);
  for (const x of catalog.TRACES) assert.ok(isKey(`tr_${x.id}`), x.id);
  for (const x of catalog.EXTRAS) assert.ok(isKey(`ex_${x.id}`), x.id);
  const used = new Set();
  for (const file of [...dir("src/lib"), ...PAGES]) {
    if (/i18n\.ts$|mock\.ts$/.test(file)) continue;
    for (const m of read(file).matchAll(/"([a-zA-Z_]\w+)"/g)) used.add(m[1]);
    for (const m of read(file).matchAll(/say\("(?:info|success|warn|error)", "(\w+)"/g)) assert.ok(isKey(m[1]), `${file}: ${m[1]}`);
  }
  // and no sentence is there for nothing
  const fromRust = app.map(([, s]) => s).join("\n");
  const idle = Object.keys(dict.en).filter((k) => !used.has(k) && !/^(accent|tr|ex|health)_/.test(k) && !fromRust.includes(`"${k}"`));
  assert.deepEqual(idle, []);
});

test("the texts follow the family's rules: no angle brackets, no stray spaces, no other program's name", () => {
  for (const lang of ["en", "tr"]) {
    for (const [k, v] of Object.entries(dict[lang])) {
      assert.doesNotMatch(v, /[<>]/, `${lang}.${k} has no angle brackets`);
      assert.doesNotMatch(v, / {2}|\s$|^\s/, `${lang}.${k} has no stray spaces`);
      assert.doesNotMatch(v, /FlexiKey|PulseTray|Lumina|TransferTCP|DuoScreen/, `${lang}.${k}`);
    }
  }
  assert.equal(fill(t("tr", "menuUpdate"), { v: "2.0.1" }), "Güncelle · v2.0.1");
});

test("what became of a job: its title and why", () => {
  assert.equal(notice("tr", "job_done", "Yedek alma"), "Yedek alma: tamamlandı.");
  assert.equal(notice("tr", "job_failed", "Yedek alma\u0001Yer kalmadı."), "Yedek alma: tamamlanamadı. Yer kalmadı.");
  assert.equal(notice("en", "job_failed", "Backup"), "Backup: not finished.", "without a reason");
  assert.equal(notice("tr", "Erişim engellendi. (os error 5)"), "Erişim engellendi. (os error 5)", "the core's own words stay");
  assert.match(read("src-tauri/src/jobs.rs"), /\\u\{1\}/, "Rust joins them the same way");
});

// ---------------------------------------------------------------- numbers, times and paths

test("sizes and times in both languages", () => {
  assert.equal(fmt.size(800, "tr"), "800 B");
  assert.equal(fmt.size(1023.8 * 1024, "tr"), "1,00 MB", "never 1024 KB");
  assert.equal(fmt.size(1.25 * 1024 ** 3, "en"), "1.25 GB");
  assert.equal(fmt.duration(135, "tr"), "2 dk 15 sn");
  assert.equal(fmt.duration(1500, "en"), "25 min");
  assert.equal(fmt.clock(7_400), "0:07");
  assert.equal(fmt.clock(3_723_000), "1:02:03");
  const now = new Date(2026, 11, 30, 9, 0);
  assert.equal(fmt.when("2026-12-30T11:05:00", "tr"), "30 Aralık 2026, 11:05");
  assert.equal(fmt.when("2026-12-30T11:05:00", "en", false), "30 December 2026");
  assert.equal(fmt.ago("2026-12-30T08:05:00", "tr", now), "bugün 08:05");
  assert.equal(fmt.ago("2026-12-29T23:59:00", "tr", now), "dün 23:59", "days are counted at midnight");
  assert.equal(fmt.ago("2026-12-20T10:00:00", "en", now), "10 days ago");
  assert.equal(fmt.ago("2026-10-01T10:00:00", "tr", now), "1 Ekim 2026");
  assert.equal(fmt.ago("", "tr", now), "");
  assert.equal(fmt.daysSince("2026-12-01T09:00:00", now), 29);
});

test("paths as Windows writes them", () => {
  assert.equal(fmt.baseName("D:\\Yedek\\a.wim"), "a.wim");
  assert.equal(fmt.folderOf("D:\\Yedek\\a.wim"), "D:\\Yedek");
  assert.equal(fmt.folderOf("D:\\a.wim"), "D:\\");
  assert.equal(fmt.join("D:\\", "a.wim"), "D:\\a.wim");
  assert.equal(fmt.driveOf("d:\\x"), "D:");
  assert.equal(fmt.driveOf("\\\\server\\x"), "");
  assert.ok(fmt.samePath("D:\\Yedek\\", "d:\\yedek"));
  assert.equal(fmt.shortPath("C:\\Users\\Deniz\\Pictures\\Uzun bir klasör adı\\Tatil", 30), "…\\Uzun bir klasör adı\\Tatil");
});

// ---------------------------------------------------------------- what is asked for

const pc = await mock.createMock("?lang=tr").call("pc");

test("a first backup needs no choices: the other disk, the computer's name, nothing worthless", () => {
  const p = asks.backupPrefs({}, pc, "Yedekleri");
  assert.equal(p.folder, "D:\\WinMint Yedekleri");
  assert.equal(p.file, "Zeytin-14-Pro");
  assert.deepEqual(p.leaveOut, ["temp", "logs"]);
  assert.equal(asks.traceWay(p.leaveOut), "all");
  assert.equal(asks.traceWay(catalog.TRACES.map((x) => x.id)), "none");
  assert.equal(asks.traceWay(["wifi", "temp", "logs"]), "own");
  const d = pc.drives[1];
  assert.equal(asks.backupMissing(p, "x", d, 50 * 1024 ** 3), null);
  assert.equal(asks.backupMissing({ ...p, file: "a/b" }, "x", d, 0), "needFile");
  assert.equal(asks.backupMissing(p, " ", d, 0), "needName");
  assert.equal(asks.backupMissing(p, "x", null, 0), "needDrive");
  assert.equal(asks.backupMissing(p, "x", { ...d, free: 1 }, 50), "needRoom");
  assert.equal(asks.backupMissing(p, "x", { ...d, format: "FAT32" }, 0), "needNotFat");
  // a drive that is no longer there: its folder is not kept
  assert.equal(asks.backupPrefs({ folder: "Z:\\Yedek" }, pc, "Yedekleri").folder, "D:\\WinMint Yedekleri");
  assert.equal(asks.backupPrefs({ leaveOut: ["wifi", "nope"], small: "x" }, pc, "Yedekleri").leaveOut.join(), "wifi");
});

test("a point is added only to a file that is there, and never to a disc", async () => {
  const found = await mock.createMock("?lang=tr").call("backups");
  const p = { ...asks.backupPrefs({}, pc, "Yedekleri"), folder: "d:\\yedekler", file: "zeytin-14" };
  const there = asks.existing(p, found);
  assert.equal(there?.points.length, 3);
  assert.equal(asks.backupAsk(p, "C:", " Şimdi ", there).add, true);
  assert.equal(asks.backupAsk(p, "C:", " Şimdi ", there).name, "Şimdi");
  assert.equal(asks.backupAsk({ ...p, make: "disc" }, "C:", "x", there).add, false);
  assert.equal(asks.backupAsk({ ...p, make: "disc", recovery: false }, "C:", "x", null).recovery, true, "a disc starts from it");
  assert.equal(asks.backupAsk(p, "C:", "x", null).add, false);
  const full = { path: "D:\\a.wim", size: 1, points: [{ leftOut: ["temp"] }] };
  assert.equal(asks.mixed(full, ["temp", "logs"]), false);
  assert.equal(asks.mixed(full, ["temp", "browsers"]), true, "the older one has the browsers in it");
  assert.equal(asks.mixed({ ...full, points: [{ leftOut: ["browsers"] }] }, ["browsers", "logs"]), false);
  assert.equal(asks.mixed(null, ["browsers"]), false);
});

test("names Windows would not take are refused before the job", () => {
  for (const ok of ["Yedek", "Zeytin 14 (yeni)", "a.b"]) assert.ok(asks.goodFile(ok), ok);
  for (const bad of ["", " ", "a:b", "CON", "nul.txt", "x.", "x ", " x", "a\\b", "a?"]) assert.ok(!asks.goodFile(bad), `"${bad}"`);
  for (const ok of ["Deniz", "Ayşe Nur"]) assert.ok(asks.goodAccount(ok), ok);
  for (const bad of ["Administrator", "a@b", "bu ad yirmi harften uzun", "x."]) assert.ok(!asks.goodAccount(bad), bad);
  for (const ok of ["PC-1", "zeytin"]) assert.ok(asks.goodComputer(ok), ok);
  for (const bad of ["12345", "-a", "a-", "çilek", "a b", "onaltiharfliisim"]) assert.ok(!asks.goodComputer(bad), bad);
  assert.ok(asks.goodId("7zip.7zip") && asks.goodId("Notepad++.Notepad++"));
  for (const bad of ["7zip", "a b.c", "x.y; del", "--id.x\""]) assert.ok(!asks.goodId(bad), bad);
  for (const x of catalog.PROGRAMS) assert.ok(asks.goodId(x.id), x.id);
});

test("a clean ISO: the groups become packages, empty names become questions", () => {
  const p = asks.cleanPrefs({ without: ["news", "nope"], account: "  " }, pc, "Diskleri");
  const ask = asks.cleanAsk(p, "D:\\w.iso");
  assert.equal(ask.account, null);
  assert.deepEqual(ask.without, ["Microsoft.BingNews", "Microsoft.BingWeather", "Microsoft.BingSearch"]);
  assert.equal(ask.region, "tr-TR");
  const d = pc.drives[1];
  assert.equal(asks.cleanMissing(p, "", d, 0), "needIso");
  assert.equal(asks.cleanMissing(p, "D:\\w.iso", d, 6e9), null);
  assert.equal(asks.cleanMissing({ ...p, account: "Guest" }, "D:\\w.iso", d, 6e9), "needAccount");
});

test("the time that is left is said only when there is something to go by", () => {
  const p = new asks.Pace();
  assert.equal(p.left(0, 0), null);
  assert.equal(p.left(1, 60_000), null);
  assert.equal(p.left(3.5, 61_000), null);
  // (from 5 on, by what came after the first checks)
  assert.equal(p.left(5, 70_000), null);
  assert.equal(p.left(10, 90_000), 360_000);
  assert.equal(p.left(20, 110_000), 160_000);
  assert.equal(p.left(40, 130_000), 60_000);
  // nothing moves: it takes longer, and then nobody knows
  assert.ok(p.left(40, 150_000) > 60_000);
  assert.equal(p.left(40, 180_000), null);
  assert.equal(p.left(100, 200_000), null);
  // the next job begins anew
  assert.equal(p.left(2, 9_000), null);
  assert.equal(p.left(4, 20_000), null);
  assert.equal(p.left(6, 40_000), 940_000);
});

// ---------------------------------------------------------------- the windows

test("every icon a page names exists", () => {
  const icon = read("src/lib/Icon.svelte");
  const has = (n, where) => assert.match(icon, new RegExp(`^ {4}${n}: '`, "m"), `${where}: ${n}`);
  for (const file of [...dir("src/lib", /\.svelte$/), ...PAGES]) {
    const src = read(file);
    for (const tag of src.matchAll(/<Icon name=(?:"(\w+)"|\{((?:[^{}]|\{[^{}]*\})*)\})/g)) {
      const names = tag[1] ? [tag[1]] : [...tag[2].matchAll(/[?:] ?"(\w+)"/g)].map((m) => m[1]);
      for (const n of names) has(n, file);
    }
    for (const m of src.matchAll(/\bicon[:=] ?"(\w+)"/g)) has(m[1], file);
  }
  for (const x of [...catalog.TRACES, ...Object.values(catalog.CARE).flat(), ...Object.values(catalog.CARE).flat().flatMap((g) => g.tools)]) has(x.icon, "catalog.ts");
});

test("every page sets the look and only the main window loads the store", () => {
  for (const page of PAGES.slice(1)) {
    const src = read(page);
    assert.doesNotMatch(src, /store\.svelte|#lib\/tr\.ts/, `${page} stands alone`);
    assert.match(src, /applyLook\(document\.documentElement,/, `${page} dresses itself`);
  }
  for (const f of ["Icon.svelte", "notice.ts"]) assert.doesNotMatch(read(`src/lib/${f}`), /store\.svelte|"\.\/tr"/, f);
});

test("what comes from files or the server never becomes markup", () => {
  for (const f of [...dir("src/lib", /\.svelte$/), ...PAGES]) if (!f.endsWith("Icon.svelte")) assert.doesNotMatch(read(f).replace(/<!--[\s\S]*?-->/g, ""), /\{@html/, f);
});

test("the production build never contains the mock", () => {
  assert.match(read("src/lib/backend.ts"), /else if \(import\.meta\.env\.DEV\) \{\s*chosen = import\("\.\/mock"\)/);
});
