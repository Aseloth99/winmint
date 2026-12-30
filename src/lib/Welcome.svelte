<script lang="ts">
  /** Shown once: what the app is for. */
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import { store } from "./store.svelte";
  import { tr } from "./tr";
  import type { Key } from "./i18n";

  const POINTS: { icon: string; title: Key; text: Key }[] = [
    { icon: "archive", title: "wBackup", text: "wBackupText" },
    { icon: "disk", title: "wDisc", text: "wDiscText" },
    { icon: "disc", title: "wClean", text: "wCleanText" },
    { icon: "wrench", title: "wCare", text: "wCareText" },
  ];
</script>

<Dialog title={tr("welcomeTitle")} icon="logo" size="wide" backdropCloses={false}>
  <ul>
    {#each POINTS as p (p.title)}
      <li><span class="ico"><Icon name={p.icon} size={18} hued /></span><span><b>{tr(p.title)}</b><small>{tr(p.text)}</small></span></li>
    {/each}
  </ul>
  {#snippet actions()}
    <button class="btn primary big" onclick={() => store.set({ welcomed: true })}>{tr("welcomeStart")}</button>
  {/snippet}
</Dialog>

<style>
  ul {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 13px;
    margin-bottom: 4px;
  }
  li {
    display: flex;
    gap: 13px;
    align-items: center;
  }
  .ico {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 13px;
    display: grid;
    place-items: center;
    color: var(--accent-text);
    box-shadow: var(--raised-sm);
  }
  li > span:last-child {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  b {
    font-weight: 650;
  }
  small {
    font-size: 12px;
    line-height: 1.4;
    color: var(--muted);
  }
</style>
