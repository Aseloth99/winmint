<script lang="ts">
  /** A folder or file that was picked, and the button that picks another. */
  import Icon from "./Icon.svelte";
  import { shortPath } from "./format";
  import { tip } from "./tip.svelte";
  import { tr } from "./tr";

  let { path, label, icon = "folder", empty = "", disabled = false, onpick }: { path: string; label: string; icon?: string; empty?: string; disabled?: boolean; onpick: () => void } = $props();
</script>

<div class="line">
  <button type="button" class="field path" {disabled} aria-label={label} {@attach tip(() => (path.length > 52 ? path : undefined))} onclick={onpick}>
    <Icon name={icon} size={15} hued />
    <span class={{ none: !path }}>{path ? shortPath(path, 52) : empty}</span>
  </button>
  <button type="button" class="btn" {disabled} onclick={onpick}>{tr(path ? "change" : "choose")}</button>
</div>

<style>
  .line {
    display: flex;
    gap: 10px;
    align-items: center;
    min-width: 0;
  }
  .path {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    overflow: hidden;
    cursor: pointer;
  }
  .path :global(svg) {
    flex: none;
  }
  span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .none {
    color: var(--muted);
  }
</style>
