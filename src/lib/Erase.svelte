<script lang="ts">
  /** The last question before a disk is erased: what is on it now, and a tick nobody sets by accident. */
  import Icon from "./Icon.svelte";
  import type { Disk } from "./api";
  import { size } from "./format";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";

  let { disk, sure = $bindable(false) }: { disk: Disk; sure: boolean } = $props();
  const used = $derived(disk.parts.reduce((sum, p) => sum + (p.drive ? p.drive.size - p.drive.free : 0), 0));
  /** What nobody can look into from here: locked by BitLocker, of another system, or without a letter. */
  const unseen = $derived(disk.parts.filter((p) => !p.drive && ["data", "shared", "other"].includes(p.kind) && p.size > 64 * 1024 ** 2));
  /** Another system may start from here. */
  const boots = $derived(disk.parts.filter((p) => p.kind === "boot"));
  const drives = $derived(disk.parts.flatMap((p) => (p.drive ? [p.drive] : [])));
</script>

<div class="well erase">
  <p class="head tone-bad"><Icon name="warning" size={17} /><b>{tr("eraseDisk")}</b></p>
  <p class="disk"><Icon name={disk.bus === "USB" ? "usb" : "disk"} size={18} hued /><b>{disk.model}</b><span class="muted">{size(disk.size, store.lang)} · {disk.bus}</span></p>
  <ul>
    {#each drives as d (d.letter)}
      <li><b>{d.letter}</b> {d.label} <span class="muted">{trf("usedOf", { used: size(d.size - d.free, store.lang) })}</span></li>
    {/each}
    {#each unseen as p (p.number)}
      <li><b>{tr("unseenPart")}</b> <span class="muted">{size(p.size, store.lang)}</span></li>
    {/each}
    {#each boots as p (p.number)}
      <li>{tr("bootPart")} <span class="muted">{size(p.size, store.lang)}</span></li>
    {/each}
    {#if !drives.length && !unseen.length && !boots.length}
      <li class="muted">{disk.parts.length ? trf("nParts", { n: disk.parts.length }) : tr(disk.blank ? "empty" : "noParts")}</li>
    {/if}
  </ul>
  {#if !disk.parts.length && !disk.blank}<p class="full tone-warn">{tr("noPartsHint")}</p>{/if}
  {#if unseen.length}<p class="full tone-warn">{tr("unseenHint")}</p>{/if}
  {#if used > 32 * 1024 ** 3}<p class="full tone-warn">{trf("fullDisk", { used: size(used, store.lang) })}</p>{/if}
</div>
<label class="sure">
  <input type="checkbox" bind:checked={sure} />
  <span class="box">{#if sure}<Icon name="check" size={13} />{/if}</span>
  <span>{tr("understood")}</span>
</label>

<style>
  .erase {
    padding: 13px 15px;
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  .head,
  .disk {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  ul {
    list-style: none;
    padding: 0 0 0 27px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .full {
    font-size: 12.5px;
    line-height: 1.45;
  }
  .sure {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 6px 2px;
    font-weight: 600;
    cursor: pointer;
  }
  input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .box {
    flex: none;
    width: 21px;
    height: 21px;
    border-radius: 7px;
    display: grid;
    place-items: center;
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--muted) 65%, transparent);
    color: #141414;
  }
  input:checked + .box {
    background: var(--bad);
    box-shadow: none;
    color: #fff;
  }
  input:focus-visible + .box {
    outline: 2px solid var(--accent-text);
    outline-offset: 2px;
  }
</style>
