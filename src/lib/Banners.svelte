<script lang="ts">
  /** The strip under the title bar: the publisher's notice (× dismisses it for good). */
  import Icon from "./Icon.svelte";
  import { store } from "./store.svelte";
  import { tr } from "./tr";

  const notice = $derived(store.app?.notice ?? null);
</script>

{#if notice}
  <div class={["banner", { info: notice.level !== "warn" }]} role="status">
    <Icon name={notice.level === "warn" ? "warning" : "info"} size={16} />
    <p>{notice.text}</p>
    {#if notice.url}
      <button class="btn sm" onclick={() => store.cmd("open_link", { url: notice.url })}><Icon name="external" size={14} />{tr("open")}</button>
    {/if}
    <button class="x" aria-label={tr("close")} onclick={() => store.set({ dismissed_notice: notice.id })}><Icon name="x" size={14} /></button>
  </div>
{/if}

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px 8px 14px;
    margin: 0 20px 10px;
    border-radius: 14px;
    color: var(--warn-text);
    background: color-mix(in srgb, var(--warn) 12%, var(--bg));
    box-shadow: var(--inset-sm);
    flex: none;
  }
  .banner.info {
    color: var(--accent-text);
    background: color-mix(in srgb, var(--accent) 10%, var(--bg));
  }
  .banner :global(svg) {
    flex: none;
  }
  p {
    flex: 1;
    min-width: 0;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--text);
  }
  .x {
    width: 26px;
    height: 26px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    flex: none;
    color: var(--muted);
    background: transparent;
  }
  .x:hover {
    color: var(--text);
    background: color-mix(in srgb, var(--text) 8%, transparent);
  }
</style>
