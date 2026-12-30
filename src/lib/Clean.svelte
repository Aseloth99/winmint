<script lang="ts">
  /** "Temiz Kurulum": out of Microsoft's ISO a new one, whose questions are answered here. */
  import Chips from "./Chips.svelte";
  import Drivers from "./Drivers.svelte";
  import Head from "./Head.svelte";
  import Icon from "./Icon.svelte";
  import PathField from "./PathField.svelte";
  import Select from "./Select.svelte";
  import Switch from "./Switch.svelte";
  import type { IsoInfo } from "./api";
  import { cleanAsk, cleanMissing, goodAccount, goodComputer, goodId } from "./asks";
  import { EXTRAS, PROGRAMS, REGIONS } from "./catalog";
  import { size } from "./format";
  import type { Key } from "./i18n";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";

  const p = $derived(store.clean!);
  const target = $derived(store.driveAt(p.folder));
  const missing = $derived(cleanMissing(p, store.iso?.path ?? "", target, store.iso?.size ?? 0));
  let looking = $state(false);

  const names = $derived(new Intl.DisplayNames(store.lang === "tr" ? "tr-TR" : "en-GB", { type: "language" }));
  function regionName(id: string): string {
    try {
      const n = names.of(id) ?? id;
      return n.charAt(0).toLocaleUpperCase(store.lang === "tr" ? "tr-TR" : "en-GB") + n.slice(1);
    } catch {
      return id;
    }
  }
  const regions = $derived([...new Set([store.pc?.region ?? "", p.region, ...REGIONS])].filter(Boolean).map((id) => ({ value: id, label: regionName(id) })));

  let zones = $state.raw<[string, string, number][]>([]);
  $effect(() => {
    void store.cmd<[string, string, number][]>("time_zones").then((z) => (zones = z ?? []));
  });
  const zoneList = $derived((zones.length ? zones : ([[p.timeZone, p.timeZone, 0]] as typeof zones)).map(([id, name]) => ({ value: id, label: name })));

  const accountOk = $derived(!p.account.trim() || goodAccount(p.account.trim()));
  const computerOk = $derived(!p.computer.trim() || goodComputer(p.computer.trim()));

  /** The well-known programs, and those the user wrote in. */
  const programs = $derived([...PROGRAMS, ...p.programs.filter((id) => !PROGRAMS.some((x) => x.id === id)).map((id) => ({ id, name: id }))]);
  let own = $state("");
  function addOwn() {
    const id = own.trim();
    if (!goodId(id)) return;
    if (!p.programs.includes(id)) store.setClean({ programs: [...p.programs, id] });
    own = "";
  }

  async function pickIso() {
    const path = await store.cmd<string | null>("pick_file", { kind: "iso" });
    if (!path) return;
    looking = true;
    const info = await store.cmd<IsoInfo>("look_into_iso", { path });
    looking = false;
    if (info) store.iso = info;
  }
  async function pick() {
    const f = await store.cmd<string | null>("pick_folder", { purpose: "iso" });
    if (f) store.setClean({ folder: f });
  }
  function go() {
    if (!missing && store.iso) void store.start({ job: "clean", ask: cleanAsk($state.snapshot(p), store.iso.path) });
  }
</script>

<Head icon="disc" title={tr("navClean")} text={tr("headClean")} />
<div class="two">
  <div class="left">
    <section class="card">
      <h3 class="card-title"><Icon name="disc" size={15} hued />{tr("isoTitle")}</h3>
      <PathField path={store.iso?.path ?? ""} icon="disc" label={tr("isoTitle")} empty={tr("isoTitle")} disabled={looking} onpick={pickIso} />
      {#if looking}
        <p class="note"><span class="spin"></span>{tr("isoLooking")}</p>
      {:else if store.iso}
        <p class="note tone-ok"><Icon name="check" size={14} />{[store.iso.windows, store.iso.language, size(store.iso.size, store.lang)].filter(Boolean).join(" · ")}</p>
      {:else}
        <p class="hint">{tr("isoText")}</p>
        <div class="get">
          <span class="muted">{tr("isoGet")}</span>
          <button class="btn sm" onclick={() => store.cmd("open_tool", { id: "iso11" })}><Icon name="external" size={13} />{tr("isoGet11")}</button>
          <button class="btn sm" onclick={() => store.cmd("open_tool", { id: "iso10" })}><Icon name="external" size={13} />{tr("isoGet10")}</button>
        </div>
      {/if}
    </section>

    <section class="card">
      <h3 class="card-title"><Icon name="check" size={15} />{tr("setup")}</h3>
      <div class="fields">
        <label><b>{tr("account")}</b><input class={["field", { bad: !accountOk }]} value={p.account} maxlength="20" spellcheck="false" placeholder={tr("accountEmpty")} oninput={(e) => store.setClean({ account: e.currentTarget.value })} /></label>
        <label><b>{tr("computer")}</b><input class={["field", { bad: !computerOk }]} value={p.computer} maxlength="15" spellcheck="false" placeholder={tr("computerEmpty")} oninput={(e) => store.setClean({ computer: e.currentTarget.value })} /></label>
        <div class="f"><b>{tr("region")}</b><Select value={p.region} choices={regions} label={tr("region")} onchange={(region) => store.setClean({ region })} /></div>
        <div class="f"><b>{tr("timeZone")}</b><Select value={p.timeZone} choices={zoneList} label={tr("timeZone")} shown={p.timeZone} onchange={(timeZone) => store.setClean({ timeZone })} /></div>
      </div>
      <p class="hint">{tr("accountHint")}</p>
      <p class="hint">{tr("diskAsked")}</p>
    </section>

    <section class="card">
      <h3 class="card-title"><Icon name="sliders" size={15} hued />{tr("ways")}</h3>
      <Switch checked={p.privacy} label={tr("privacy")} hint={tr("privacyHint")} onchange={(privacy) => store.setClean({ privacy })} />
      <Switch checked={p.oldComputer} label={tr("oldComputer")} hint={tr("oldComputerHint")} onchange={(oldComputer) => store.setClean({ oldComputer })} />
      <Switch checked={p.noEncryption} label={tr("noEncryption")} hint={tr("noEncryptionHint")} onchange={(noEncryption) => store.setClean({ noEncryption })} />
    </section>

    <section class="card">
      <h3 class="card-title"><Icon name="eraser" size={15} hued />{tr("extras")}</h3>
      <p class="hint">{tr("extrasHint")}</p>
      <Chips out items={EXTRAS.map((e) => ({ id: e.id, label: tr(`ex_${e.id}` as Key) }))} on={p.without} label={tr("extras")} onchange={(without) => store.setClean({ without })} />
    </section>

    <section class="card">
      <h3 class="card-title"><Icon name="download" size={15} hued />{tr("programs")}</h3>
      <p class="hint">{tr("programsHint")}</p>
      <Chips items={programs.map((x) => ({ id: x.id, label: x.name }))} on={p.programs} label={tr("programs")} onchange={(ids) => store.setClean({ programs: ids })} />
      <div class="ownline">
        <input class={["field", { bad: !!own.trim() && !goodId(own.trim()) }]} bind:value={own} spellcheck="false" maxlength="128" placeholder={tr("ownProgram")} aria-label={tr("ownProgram")} onkeydown={(e) => e.key === "Enter" && addOwn()} />
        <button class="btn" disabled={!goodId(own.trim())} onclick={addOwn}><Icon name="plus" size={15} />{tr("add")}</button>
      </div>
    </section>

    <section class="card">
      <h3 class="card-title"><Icon name="chip" size={15} />{tr("cleanDrivers")}</h3>
      <p class="hint">{tr("cleanDriversHint")}</p>
      <Drivers folders={p.drivers} onchange={(drivers) => store.setClean({ drivers })} />
      <button class="link" onclick={() => store.go("update")}>{tr("myDrivers")}</button>
    </section>
  </div>

  <aside class="card sum">
    <b class="sumhead">{tr("cleanSummary")}</b>
    <span class="lbl">{tr("folder")}</span>
    <button class="field pathbtn" onclick={pick}><Icon name="folder" size={15} hued /><span>{p.folder}</span></button>
    <span class="lbl">{tr("fileName")}</span>
    <div class="nameline">
      <input class={["field", { bad: missing === "needFile" }]} value={p.file} maxlength="100" spellcheck="false" aria-label={tr("fileName")} oninput={(e) => store.setClean({ file: e.currentTarget.value })} />
      <span class="muted">.iso</span>
    </div>
    <dl>
      {#if store.iso}
        <dt>{tr("guess")}</dt>
        <dd>{size(store.iso.size, store.lang)}</dd>
      {/if}
      {#if target}
        <dt>{trf("onDrive", { drive: target.letter })}</dt>
        <dd>{trf("freeOf", { free: size(target.free, store.lang), size: size(target.size, store.lang) })}</dd>
      {/if}
    </dl>
    <Switch inline checked={p.check} label={tr("check")} onchange={(check) => store.setClean({ check })} />
    {#if missing}<p class={["note", missing === "needIso" ? "tone-muted" : "tone-bad"]}><Icon name={missing === "needIso" ? "info" : "warning"} size={14} />{tr(missing)}</p>{/if}
    <button class="btn primary big" disabled={!!missing || store.running || looking} onclick={go}><Icon name="disc" size={17} />{tr("cleanGo")}</button>
    <p class="hint center">{tr("noAdminHint")}</p>
  </aside>
</div>

<style>
  .get {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 13px 18px;
  }
  .fields label,
  .f {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .fields b {
    font-weight: 600;
    font-size: 12.5px;
  }
  .ownline {
    display: flex;
    gap: 10px;
  }
  .ownline .field {
    flex: 1;
  }
  .link {
    align-self: flex-start;
    padding: 2px 0;
    background: transparent;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--accent-text);
  }
  .link:hover {
    text-decoration: underline;
  }
  .sumhead {
    font-size: 14px;
    font-weight: 650;
  }
  .pathbtn {
    display: flex;
    align-items: center;
    gap: 9px;
    text-align: left;
  }
  .pathbtn :global(svg) {
    flex: none;
  }
  .pathbtn span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
