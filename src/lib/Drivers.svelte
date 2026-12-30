<script lang="ts">
  /** Folders with drivers: a short list, each with its ×, and the button that adds one. */
  import Icon from "./Icon.svelte";
  import { samePath, shortPath } from "./format";
  import { store } from "./store.svelte";
  import { tip } from "./tip.svelte";
  import { tr } from "./tr";

  let { folders, onchange }: { folders: string[]; onchange: (f: string[]) => void } = $props();

  async function add() {
    const f = await store.cmd<string | null>("pick_folder", { purpose: "drivers" });
    if (f && !folders.some((x) => samePath(x, f))) onchange([...folders, f]);
  }
</script>

{#each folders as f (f)}
  <div class="one well">
    <Icon name="folder" size={15} hued />
    <span {@attach tip(() => (f.length > 56 ? f : undefined))}>{shortPath(f, 56)}</span>
    <button type="button" class="x" aria-label={tr("remove")} onclick={() => onchange(folders.filter((x) => x !== f))}><Icon name="x" size={13} /></button>
  </div>
{/each}
<div><button type="button" class="btn sm" onclick={add}><Icon name="plus" size={14} />{tr("addFolder")}</button></div>

<style>
  .one {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 8px 7px 12px;
  }
  span {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
  }
  .x {
    width: 24px;
    height: 24px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    background: transparent;
    color: var(--muted);
  }
  .x:hover {
    color: var(--bad-text);
  }
</style>
