<script lang="ts">
  /** "USB'ye Yaz": the ISO, the drive, one last look. */
  import Dialog from "./Dialog.svelte";
  import DiskPick from "./DiskPick.svelte";
  import Erase from "./Erase.svelte";
  import Head from "./Head.svelte";
  import Icon from "./Icon.svelte";
  import PathField from "./PathField.svelte";
  import Ventoy from "./Ventoy.svelte";
  import type { Disk, Stick } from "./api";
  import { ago, baseName, samePath } from "./format";
  import { store } from "./store.svelte";
  import { tr } from "./tr";

  let disk = $state.raw<Disk | null>(null);
  let asking = $state(false);
  let sure = $state(false);
  let sticks = $state.raw<Stick[]>([]);
  /** What is chosen to be erased has Ventoy on it. */
  const ventoy = $derived(!!disk && sticks.some((s) => s.number === disk!.number));
  /** The discs that were made here, the newest first, each once. */
  const recent = $derived.by(() => {
    const all = (store.app?.past ?? []).filter((x) => x.job !== "ventoy" && x.path && /\.iso$/i.test(x.path) && (x.how === "done" || x.how === "warned"));
    return all.filter((x, i) => all.findIndex((y) => samePath(y.path!, x.path!)) === i).slice(0, 4);
  });
  async function pick() {
    const path = await store.cmd<string | null>("pick_file", { kind: "iso" });
    if (path) store.usbIso = path;
  }
  function go() {
    if (!disk || !sure || !store.usbIso) return;
    asking = false;
    void store.start({ job: "usb", ask: { iso: store.usbIso, disk: { number: disk.number, mark: disk.mark } } });
  }
</script>

<Head icon="usb" title={tr("navUsb")} text={tr("headUsb")} />
<section class="card">
  <h3 class="card-title"><Icon name="disc" size={15} hued />{tr("usbIso")}</h3>
  <PathField path={store.usbIso} icon="disc" label={tr("usbIso")} empty={tr("pickIso")} onpick={pick} />
  {#if recent.length}
    <div class="recent">
      <span class="muted">{tr("usbRecent")}</span>
      {#each recent as r (r.path)}
        <button class={["btn sm", { on: samePath(r.path!, store.usbIso) }]} onclick={() => (store.usbIso = r.path!)}><Icon name="disc" size={13} />{baseName(r.path!)}<small>{ago(r.when, store.lang)}</small></button>
      {/each}
    </div>
  {/if}
  <p class="hint">{tr("usbIsoText")}</p>
</section>
<Ventoy iso={store.usbIso} bind:found={sticks} />
<section class="card">
  <h3 class="card-title"><Icon name="usb" size={15} hued />{tr("usbDisk")}</h3>
  <DiskPick usb file={store.usbIso || null} value={disk} onchange={(d) => (disk = d)} />
  {#if ventoy}<p class="note tone-warn"><Icon name="warning" size={14} />{tr("ventoyErase")}</p>{/if}
  <p class="hint">{tr("eraseWarn")} {tr("usbHint")}</p>
</section>
<div class="go">
  {#if !store.usbIso || !disk}<span class="muted">{tr(store.usbIso ? "needDisk" : "pickIso")}</span>{/if}
  <button class="btn primary big" disabled={!store.usbIso || !disk || store.running} onclick={() => ((sure = false), (asking = true))}><Icon name="usb" size={17} />{tr("usbGo")}</button>
</div>

{#if asking && disk}
  <Dialog title={tr("sureTitle")} icon="usb" size="wide" backdropCloses={false} onClose={() => (asking = false)}>
    {#if ventoy}<p class="note tone-warn"><Icon name="warning" size={14} />{tr("ventoyErase")}</p>{/if}
    <Erase {disk} bind:sure />
    {#snippet actions()}
      <button class="btn" onclick={() => (asking = false)}>{tr("cancel")}</button>
      <button class="btn danger" disabled={!sure} onclick={go}><Icon name="usb" size={15} />{tr("usbGo")}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .recent {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .recent small {
    font-weight: 400;
    color: var(--muted);
  }
  .recent .on {
    color: var(--accent-text);
    box-shadow: var(--inset-sm);
  }
  .go {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 16px;
  }
</style>
