<script lang="ts">
  /**
   * The disks to choose from, with what is on them: nobody should have to know "Disk 1". One that cannot be chosen says
   * why and cannot be pressed.
   */
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import type { Disk, Part } from "./api";
  import { size } from "./format";
  import { store } from "./store.svelte";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";

  let {
    usb = false,
    file = null,
    index = 0,
    value,
    onchange,
  }: {
    /** Only USB drives. */
    usb?: boolean;
    /** What is to go onto it: too small a disk, or the one it lies on, cannot be chosen. */
    file?: string | null;
    index?: number;
    value: Disk | null;
    onchange: (d: Disk | null) => void;
  } = $props();

  let disks = $state.raw<Disk[] | null>(null);
  let asked = 0;

  export async function look(): Promise<void> {
    const n = ++asked;
    const list = (await store.cmd<Disk[]>("disks", { usb, file, index })) ?? [];
    if (n !== asked) return;
    disks = list;
    const same = value && list.find((d) => d.number === value!.number && d.mark === value!.mark && !d.why);
    onchange(same ?? null);
  }
  $effect(() => {
    void [usb, file, index];
    disks = null;
    void look();
  });
  // a drive that is plugged in shows up by itself
  onMount(() => {
    const t = setInterval(() => document.visibilityState === "visible" && void look(), 4000);
    return () => clearInterval(t);
  });

  const parts = (d: Disk) => d.parts.filter((p) => p.size > 0);
  const name = (p: Part) => (p.drive ? `${p.drive.letter} ${p.drive.label}`.trim() : "");
  const say = (p: Part) => (p.drive ? `${name(p)} · ${trf("usedOf", { used: size(p.drive.size - p.drive.free, store.lang) })}` : size(p.size, store.lang));
</script>

{#if disks === null}
  <p class="wait"><span class="spin"></span></p>
{:else if !disks.length}
  <div class="none well">
    <Icon name={usb ? "usb" : "disk"} size={20} hued />
    <p>{tr(usb ? "noUsb" : "noDisks")}</p>
    <button class="btn sm" onclick={look}><Icon name="refresh" size={14} />{tr("refresh")}</button>
  </div>
{:else}
  <div class="disks" role="radiogroup" aria-label={tr("whichDisk")}>
    {#each disks as d (d.number)}
      {const on = $derived(value?.number === d.number)}
      <button type="button" class={["disk", { on }]} role="radio" aria-checked={on} disabled={!!d.why} onclick={() => onchange(d)}>
        <span class="top">
          <Icon name={d.bus === "USB" ? "usb" : "disk"} size={19} hued />
          <span class="who"><b>{d.model}</b><small>{size(d.size, store.lang)} · {d.bus} · {d.parts.length ? trf("nParts", { n: d.parts.length }) : tr(d.blank ? "empty" : "noParts")}</small></span>
          <span class="radio">{#if on}<i></i>{/if}</span>
        </span>
        {#if parts(d).length}
          <span class="map">
            {#each parts(d) as p (p.number)}
              <span class={["part", p.kind]} style:flex-grow={Math.max(p.size / d.size, 0.05)} {@attach tip(() => say(p))}>
                {#if p.drive}<i style:width="{(1 - p.drive.free / Math.max(1, p.drive.size)) * 100}%"></i>{/if}
                <em>{name(p)}</em>
              </span>
            {/each}
          </span>
        {/if}
        {#if d.why}<span class="why"><Icon name="ban" size={13} />{d.why}</span>{/if}
      </button>
    {/each}
  </div>
{/if}

<style>
  .wait {
    padding: 22px;
    display: grid;
    place-items: center;
  }
  .none {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px;
  }
  .none p {
    flex: 1;
    font-size: 12.5px;
    color: var(--muted);
  }
  .disks {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .disk {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 14px;
    box-shadow: var(--raised-sm);
    text-align: left;
    transition: box-shadow 0.15s;
  }
  .disk.on {
    box-shadow:
      var(--inset-sm),
      0 0 0 2px var(--accent);
  }
  .disk:disabled {
    cursor: default;
  }
  .disk:disabled .top,
  .disk:disabled .map {
    opacity: 0.5;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .who b {
    font-weight: 650;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    font-size: 12px;
    color: var(--muted);
  }
  .radio {
    flex: none;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    box-shadow: var(--inset-sm);
  }
  .radio i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
  }
  .map {
    display: flex;
    gap: 3px;
  }
  .part {
    position: relative;
    flex: 1 1 0;
    min-width: 8px;
    height: 24px;
    border-radius: 7px;
    overflow: hidden;
    display: flex;
    align-items: center;
    background: color-mix(in srgb, var(--muted) 22%, transparent);
  }
  .part i {
    position: absolute;
    inset: 0 auto 0 0;
    background: color-mix(in srgb, var(--accent) 38%, transparent);
  }
  .part em {
    position: relative;
    padding: 0 8px;
    font-style: normal;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .part.recovery {
    background: color-mix(in srgb, var(--warn) 34%, transparent);
  }
  .why {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    color: var(--warn-text);
  }
</style>
