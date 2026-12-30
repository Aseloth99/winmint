<script lang="ts">
  /** "Yedeklerim": every backup file that was found with its points in time, and what can be done with one. */
  import Deploy from "./Deploy.svelte";
  import Head from "./Head.svelte";
  import Icon from "./Icon.svelte";
  import type { Found, Point } from "./api";
  import { ago, baseName, folderOf, samePath, shortPath, size, when } from "./format";
  import { store } from "./store.svelte";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";

  let chosen = $state.raw<{ file: Found; point: Point } | null>(null);
  /** Files opened by hand: they need not lie in a known folder. */
  let extra = $state.raw<Found[]>([]);
  const all = $derived([...extra.filter((e) => !store.found?.some((f) => samePath(f.path, e.path))), ...(store.found ?? [])]);

  function toUsb(path: string) {
    store.usbIso = path;
    store.go("usb");
  }
  async function addFolder() {
    if (await store.cmd<string | null>("pick_folder", { purpose: "backups" })) await store.lookForBackups();
  }
  async function openFile() {
    const path = await store.cmd<string | null>("pick_file", { kind: "wim" });
    if (!path) return;
    const f = await store.cmd<Found>("look_into_backup", { path });
    if (f) extra = [f, ...extra.filter((e) => !samePath(e.path, f.path))];
  }
</script>

<Head icon="history" title={tr("navRestore")} text={tr("headRestore")}>
  <button class="btn" onclick={openFile}><Icon name="file" size={15} />{tr("openFile")}</button>
  <button class="btn" onclick={addFolder}><Icon name="plus" size={15} />{tr("addFolder")}</button>
  <button class="icon-btn" aria-label={tr("refresh")} {@attach tip(() => tr("refresh"))} onclick={() => store.lookForBackups()}><Icon name="refresh" /></button>
</Head>

{#if store.found === null && !extra.length}
  <div class="empty"><span class="spin"></span></div>
{:else if !all.length}
  <section class="card empty">
    <span class="big"><Icon name="archive" size={26} /></span>
    <b>{tr("restoreNone")}</b>
    <p>{tr("restoreNoneText")}</p>
    <button class="btn primary" onclick={() => store.go("backup")}>{tr("navBackup")}</button>
  </section>
{:else}
  {#each all as f (f.path)}
    <section class="card file">
      <header>
        <span class="fico"><Icon name={f.disc ? "disc" : "archive"} size={19} hued /></span>
        <div>
          <h3>{baseName(f.path)}</h3>
          <small {@attach tip(() => f.path)}>{shortPath(folderOf(f.path), 62)} · {size(f.size, store.lang)} · {f.disc ? tr("makeDisc") : f.points.length === 1 ? tr("onePoint") : trf("points", { n: f.points.length })}</small>
        </div>
        <button class="icon-btn" aria-label={tr("showInFolder")} {@attach tip(() => tr("showInFolder"))} onclick={() => store.cmd("show_file", { path: f.path })}><Icon name="folder" size={15} /></button>
      </header>
      <ol>
        {#each [...f.points].reverse() as p (p.index)}
          <li>
            <span class="dot" aria-hidden="true"></span>
            <div class="what">
              <b>{p.name}</b>
              <small {@attach tip(() => (p.date ? when(p.date, store.lang) : undefined))}>{[ago(p.date, store.lang), p.computer, p.windows, p.bytes ? trf("unpacked", { size: size(p.bytes, store.lang) }) : ""].filter(Boolean).join(" · ")}</small>
              {#if p.leftOut.length > 2}<small>{trf("withoutPersonal", { n: p.leftOut.length })}</small>{/if}
            </div>
            {#if f.disc}
              <button class="btn sm" disabled={store.running} {@attach tip(() => tr("discTip"))} onclick={() => toUsb(f.path)}><Icon name="usb" size={14} />{tr("jobToUsb")}</button>
            {:else}
              <button class="btn sm" disabled={store.running} {@attach tip(() => tr("peekTip"))} onclick={() => store.start({ job: "peek", ask: { image: f.path, index: p.index } })}><Icon name="eye" size={14} />{tr("peek")}</button>
              <button class="btn sm" disabled={store.running} {@attach tip(() => tr("deployTip"))} onclick={() => (chosen = { file: f, point: p })}><Icon name="disk" size={14} />{tr("deploy")}</button>
            {/if}
          </li>
        {/each}
      </ol>
    </section>
  {/each}
{/if}
{#if chosen}<Deploy file={chosen.file} point={chosen.point} onClose={() => (chosen = null)} />{/if}

<style>
  .file {
    gap: 6px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .fico {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 13px;
    display: grid;
    place-items: center;
    box-shadow: var(--raised-sm);
  }
  header > div {
    flex: 1;
    min-width: 0;
  }
  h3 {
    font-size: 14.5px;
    font-weight: 650;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    display: block;
    font-size: 12px;
    line-height: 1.45;
    color: var(--muted);
  }
  ol {
    list-style: none;
    padding: 4px 0 0 19px;
  }
  li {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 0 9px 27px;
  }
  /* the points hang on a line, the newest on top */
  li::before {
    content: "";
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 2px;
    border-radius: 1px;
    background: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  li:first-child::before {
    top: 50%;
  }
  li:last-child::before {
    bottom: 50%;
  }
  li:only-child::before {
    display: none;
  }
  .dot {
    position: absolute;
    left: -4px;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--accent);
  }
  .what {
    flex: 1;
    min-width: 0;
  }
  .what b {
    font-weight: 600;
  }
  .what small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
