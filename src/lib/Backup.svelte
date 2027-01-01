<script lang="ts">
  /** "Yedek Al": what, where, which personal things, and beside it the sum of it all with the button. */
  import Chips from "./Chips.svelte";
  import Head from "./Head.svelte";
  import Icon from "./Icon.svelte";
  import PathField from "./PathField.svelte";
  import Switch from "./Switch.svelte";
  import { backupAsk, backupMissing, existing, mixed, traceWay } from "./asks";
  import { TRACES, WORTHLESS } from "./catalog";
  import { size, when } from "./format";
  import type { Key } from "./i18n";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";

  const p = $derived(store.backup!);
  const from = $derived(store.windows.find((d) => d.letter === store.source) ?? null);
  const target = $derived(store.driveAt(p.folder));
  const there = $derived(p.make === "image" ? existing(p, store.found ?? []) : null);
  /** Adding a cleaned backup to a file with full ones has to be said out loud, every time. */
  const mix = $derived(mixed(there, p.leaveOut));
  let mixAnyway = $state(false);
  const add = $derived(mix ? mixAnyway : p.add);
  const adding = $derived(!!there && add);
  /** Its own list was opened, although it still says the same as one of the two ways. */
  let own = $state(false);
  const way = $derived(own ? "own" : traceWay(p.leaveOut));

  const stamp = when(new Date(Date.now() - new Date().getTimezoneOffset() * 60_000).toISOString().slice(0, 19), store.lang);
  const name = $derived(store.pointName.trim() || stamp);

  let guess = $state.raw<[number, number] | null>(null);
  $effect(() => {
    const args = { source: store.source, small: p.small, filesOut: p.leaveOut.includes("files") };
    if (!args.source) return;
    let gone = false;
    void store.cmd<[number, number]>("guess", args).then((g) => !gone && (guess = g ?? null));
    return () => (gone = true);
  });
  const missing = $derived(backupMissing(p, name, target, adding ? 0 : (guess?.[0] ?? 0)));
  const tight = $derived(!missing && !adding && !!guess && !!target && target.free < guess[1] * 1.1);
  const failing = $derived(!!target && store.failing.includes(target.letter));
  const sameDisk = $derived(!!from && !!target && from.disk !== null && from.disk === target.disk);

  /** Said before the button is pressed: both can spoil a long job. */
  const restart = $derived(!!store.pc?.now.restartPending && store.source === store.pc.system);
  let onBattery = $state(false);
  $effect(() => {
    if (!store.pc?.now.battery) return;
    const ask = async () => (onBattery = (await store.cmd<boolean>("on_battery")) ?? false);
    void ask();
    const t = setInterval(() => void ask(), 5000);
    return () => clearInterval(t);
  });

  const MAKE: { id: "image" | "disc"; icon: string; title: Key; text: Key }[] = [
    { id: "image", icon: "archive", title: "makeImage", text: "makeImageHint" },
    { id: "disc", icon: "disc", title: "makeDisc", text: "makeDiscHint" },
  ];
  const WAYS: { id: "all" | "none" | "own"; title: Key; text: Key }[] = [
    { id: "all", title: "wayAll", text: "wayAllHint" },
    { id: "none", title: "wayNone", text: "wayNoneHint" },
    { id: "own", title: "wayOwn", text: "wayOwnHint" },
  ];
  function choose(w: "all" | "none" | "own") {
    own = w === "own";
    if (w !== "own") store.setBackup({ leaveOut: w === "all" ? [...WORTHLESS] : TRACES.map((x) => x.id) });
  }
  async function pick() {
    const f = await store.cmd<string | null>("pick_folder", { purpose: "backup" });
    if (f) store.setBackup({ folder: f });
  }
  async function go() {
    if (missing) return;
    if (await store.start({ job: "backup", ask: backupAsk({ ...$state.snapshot(p), add }, store.source, name, there) })) store.pointName = "";
  }
</script>

<Head icon="archive" title={tr("navBackup")} text={tr("headBackup")} />
<div class="two">
  <div class="left">
    {#if store.windows.length > 1}
      <section class="card">
        <h3 class="card-title"><Icon name="monitor" size={15} hued />{tr("backupWhat")}</h3>
        <div class="seg">
          {#each store.windows as w (w.letter)}
            <button class={{ on: store.source === w.letter }} onclick={() => (store.source = w.letter)}>{w.letter === store.pc?.system ? trf("careThis", { drive: w.letter }) : trf("careOther", { drive: w.letter, label: w.label })}</button>
          {/each}
        </div>
      </section>
    {/if}

    <section class="card">
      <h3 class="card-title"><Icon name="save" size={15} hued />{tr("backupWhere")}</h3>
      <div class="makes" role="radiogroup" aria-label={tr("backupWhere")}>
        {#each MAKE as m (m.id)}
          {const on = $derived(p.make === m.id)}
          <button class={["make", { on }]} role="radio" aria-checked={on} disabled={m.id === "disc" && !store.app?.canDisc} onclick={() => store.setBackup({ make: m.id })}>
            <span class="mt"><Icon name={m.icon} size={18} hued /><b>{tr(m.title)}</b>{#if on}<span class="tick"><Icon name="check" size={12} /></span>{/if}</span>
            <small>{tr(m.id === "disc" && !store.app?.canDisc ? "noDiscHere" : m.text)}</small>
          </button>
        {/each}
      </div>
      {#if p.make === "disc"}
        <ol class="how">
          {#each ["isoHow1", "isoHow2", "isoHow3", "isoHow4"] as const as k, n (k)}<li><span>{n + 1}</span>{tr(k)}</li>{/each}
        </ol>
      {/if}
      <div class="grid">
        <span class="lbl">{tr("folder")}</span>
        <PathField path={p.folder} label={tr("folder")} onpick={pick} />
        <span class="lbl">{tr("fileName")}</span>
        <div class="nameline">
          <input class={["field", { bad: missing === "needFile" }]} value={p.file} maxlength="100" spellcheck="false" aria-label={tr("fileName")} oninput={(e) => store.setBackup({ file: e.currentTarget.value })} />
          <span class="muted">{p.make === "disc" ? ".iso" : ".wim"}</span>
        </div>
      </div>
      {#if there}
        <Switch checked={add} label={tr("addPoint")} hint={add ? trf("addPointHint", { n: there.points.length }) : tr("addPointOff")} onchange={(v) => (mix ? (mixAnyway = v) : store.setBackup({ add: v }))} />
        {#if mix}<p class="note tone-warn"><Icon name="warning" size={14} />{tr("mixed")}</p>{/if}
      {/if}
      {#if sameDisk}<p class="note tone-warn"><Icon name="warning" size={14} />{tr("sameDisk")}</p>{/if}
    </section>

    <section class="card">
      <h3 class="card-title"><Icon name="eye" size={15} hued />{tr("personal")}</h3>
      <div class="seg wide">
        {#each WAYS as w (w.id)}<button class={{ on: way === w.id }} onclick={() => choose(w.id)}>{tr(w.title)}</button>{/each}
      </div>
      <p class="hint">{tr(WAYS.find((w) => w.id === way)!.text)}</p>
      {#if way === "own"}
        <Chips out items={TRACES.map((x) => ({ id: x.id, icon: x.icon, label: tr(`tr_${x.id}` as Key) }))} on={p.leaveOut} label={tr("personal")} onchange={(leaveOut) => store.setBackup({ leaveOut })} />
      {/if}
      {#if p.leaveOut.includes("files") && store.source === store.pc?.system && store.pc.folders.length}
        <p class="hint">{trf("foldersStay", { drive: store.source, list: store.pc.folders.slice(0, 6).join(", ") + (store.pc.folders.length > 6 ? " …" : "") })}</p>
      {/if}
    </section>

    <section class="card">
      <h3 class="card-title"><Icon name="sliders" size={15} hued />{tr("options")}</h3>
      <Switch checked={p.small} label={tr("small")} hint={tr("smallHint")} onchange={(v) => store.setBackup({ small: v })} />
      <Switch checked={p.check} label={tr("check")} hint={tr("checkHint")} onchange={(v) => store.setBackup({ check: v })} />
      {#if p.make === "image"}<Switch checked={p.recovery} label={tr("recovery")} hint={tr("recoveryHint")} onchange={(v) => store.setBackup({ recovery: v })} />{/if}
    </section>
  </div>

  <aside class="card sum">
    <span class="lbl">{tr("pointName")}</span>
    <input class="field" bind:value={store.pointName} placeholder={stamp} maxlength="120" aria-label={tr("pointName")} />
    <p class="hint">{tr("pointNameHint")}</p>
    <dl>
      <dt>{tr("backupWhat")}</dt>
      <dd>{from ? trf("backupRead", { size: size(from.read, store.lang) }) : "—"}</dd>
      <dt>{tr("guess")}</dt>
      <dd>
        {#if adding}{tr("addGuess")}{:else if guess}{trf("guessRange", { from: size(guess[0], store.lang), to: size(guess[1], store.lang) })}{:else}…{/if}
      </dd>
      {#if target}
        <dt>{trf("onDrive", { drive: target.letter })}</dt>
        <dd>{trf("freeOf", { free: size(target.free, store.lang), size: size(target.size, store.lang) })}</dd>
      {/if}
    </dl>
    {#if missing}<p class="note tone-bad"><Icon name="warning" size={14} />{tr(missing)}</p>{:else if tight}<p class="note tone-warn"><Icon name="warning" size={14} />{tr("tight")}</p>{/if}
    {#if failing}<p class="note tone-bad"><Icon name="warning" size={14} />{trf("targetFailing", { drive: target!.letter })}</p>{/if}
    {#if restart}<p class="note tone-warn"><Icon name="power" size={14} />{tr("restartFirst")}</p>{/if}
    {#if onBattery}<p class="note tone-warn"><Icon name="battery" size={14} />{tr("onBattery")}</p>{/if}
    <button class="btn primary big" disabled={!!missing || store.running} onclick={go}><Icon name={p.make === "disc" ? "disc" : "archive"} size={17} />{tr(p.make === "disc" ? "isoGo" : "backupGo")}</button>
    <p class="hint center">{tr("adminHint")} {tr("sleepHint")}</p>
  </aside>
</div>

<style>
  /* what to do with the ISO, for those who meet the idea for the first time */
  .how {
    list-style: none;
    padding: 4px 2px;
    display: grid;
    gap: 7px;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--muted);
  }
  .how li {
    display: flex;
    gap: 10px;
  }
  .how span {
    flex: none;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    font-size: 11px;
    font-weight: 700;
    color: var(--accent-text);
    box-shadow: var(--raised-sm);
  }
  .makes {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 14px;
  }
  .make {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 13px 15px;
    border-radius: 14px;
    box-shadow: var(--raised-sm);
    text-align: left;
    transition: box-shadow 0.15s;
  }
  .make.on {
    box-shadow:
      var(--inset-sm),
      0 0 0 2px var(--accent);
  }
  .make:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .mt {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  .mt b {
    flex: 1;
    font-weight: 650;
  }
  .tick {
    display: grid;
    place-items: center;
    width: 19px;
    height: 19px;
    border-radius: 50%;
    background: var(--accent-fill);
    color: var(--on-accent);
  }
  small {
    font-size: 12px;
    line-height: 1.45;
    color: var(--muted);
  }
  .grid {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 11px 16px;
    padding-top: 4px;
  }
  .grid .lbl {
    font-weight: 600;
  }
  .seg.wide {
    display: flex;
  }
  .seg.wide button {
    flex: 1;
    min-height: 30px;
  }
</style>
