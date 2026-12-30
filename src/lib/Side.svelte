<script lang="ts">
  /** The pages, in the order one needs them, and how full Windows' own drive is. */
  import Icon from "./Icon.svelte";
  import { size } from "./format";
  import type { Key } from "./i18n";
  import { store, type Page } from "./store.svelte";
  import { tr, trf } from "./tr";

  const GROUPS: { title: Key | null; pages: { id: Page; icon: string; key: Key }[] }[] = [
    { title: null, pages: [{ id: "home", icon: "home", key: "navHome" }] },
    {
      title: "navGroupBackup",
      pages: [
        { id: "backup", icon: "archive", key: "navBackup" },
        { id: "restore", icon: "history", key: "navRestore" },
      ],
    },
    {
      title: "navGroupInstall",
      pages: [
        { id: "clean", icon: "disc", key: "navClean" },
        { id: "usb", icon: "usb", key: "navUsb" },
      ],
    },
    {
      title: "navGroupCare",
      pages: [
        { id: "repair", icon: "wrench", key: "navRepair" },
        { id: "update", icon: "refresh", key: "navUpdate" },
        { id: "security", icon: "shield", key: "navSecurity" },
      ],
    },
  ];
  const own = $derived(store.pc?.drives.find((d) => d.letter === store.pc?.system) ?? null);
  const used = $derived(own ? 1 - own.free / Math.max(1, own.size) : 0);
</script>

<nav class="side" aria-label={tr("appName")}>
  {#each GROUPS as g (g.title)}
    {#if g.title}<h4>{tr(g.title)}</h4>{/if}
    {#each g.pages as p (p.id)}
      <button class={{ on: store.view === p.id }} aria-current={store.view === p.id ? "page" : undefined} onclick={() => store.go(p.id)}>
        <Icon name={p.icon} size={16} hued />
        <span>{tr(p.key)}</span>
      </button>
    {/each}
  {/each}
  <span class="grow"></span>
  {#if own}
    <div class="room">
      <p><b>{own.letter}</b><span>{trf("freeOf", { free: size(own.free, store.lang), size: size(own.size, store.lang) })}</span></p>
      <div class="bar-track"><i class={["bar-fill", { full: used > 0.92 }]} style:width="{used * 100}%"></i></div>
    </div>
  {/if}
</nav>

<style>
  .side {
    flex: none;
    width: 212px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 8px;
    border-radius: 18px;
    box-shadow: var(--inset-sm);
    overflow-y: auto;
  }
  h4 {
    font-size: 11px;
    font-weight: 650;
    letter-spacing: 0.02em;
    color: var(--muted);
    padding: 12px 12px 4px;
  }
  button {
    flex: none;
    display: flex;
    align-items: center;
    gap: 11px;
    height: 38px;
    padding: 0 12px;
    border-radius: 11px;
    background: transparent;
    color: var(--muted);
    font-weight: 600;
    text-align: left;
    transition:
      color 0.15s,
      box-shadow 0.15s;
  }
  button:hover:not(.on) {
    color: var(--text);
  }
  button.on {
    color: var(--text);
    background: var(--bg);
    box-shadow: var(--raised-sm);
  }
  button span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .grow {
    flex: 1;
    min-height: 10px;
  }
  .room {
    padding: 8px 12px 8px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .room p {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .room b {
    color: var(--text);
  }
  .room .bar-track {
    height: 6px;
  }
  .full {
    background: var(--bad);
  }
</style>
