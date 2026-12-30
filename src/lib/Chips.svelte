<script lang="ts">
  /** Things to tick, side by side: a press turns one on or off. */
  import Icon from "./Icon.svelte";

  let {
    items,
    on,
    label,
    out = false,
    onchange,
  }: {
    items: { id: string; label: string; icon?: string }[];
    /** The ids that are on. */
    on: string[];
    label: string;
    /** On means "stays out": shown in the colour of a warning, with an ×. */
    out?: boolean;
    onchange: (on: string[]) => void;
  } = $props();

  const flip = (id: string) => onchange(on.includes(id) ? on.filter((x) => x !== id) : [...on, id]);
</script>

<div class={["chips", { out }]} role="group" aria-label={label}>
  {#each items as i (i.id)}
    {const is = $derived(on.includes(i.id))}
    <button type="button" class={{ on: is }} role="checkbox" aria-checked={is} onclick={() => flip(i.id)}>
      <span class="box">{#if is}<Icon name={out ? "x" : "check"} size={11} />{/if}</span>
      {#if i.icon}<Icon name={i.icon} size={14} hued />{/if}
      <span>{i.label}</span>
    </button>
  {/each}
</div>

<style>
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 9px;
    padding: 3px 1px;
  }
  button {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    padding: 0 13px 0 9px;
    border-radius: 11px;
    box-shadow: var(--raised-sm);
    font-size: 12.5px;
    font-weight: 550;
    transition:
      box-shadow 0.15s,
      color 0.15s;
  }
  button:hover {
    color: var(--accent-text);
  }
  button.on {
    box-shadow: var(--inset-sm);
  }
  .box {
    flex: none;
    width: 17px;
    height: 17px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--muted) 55%, transparent);
    color: var(--on-accent);
  }
  .on .box {
    background: var(--accent-fill);
    box-shadow: none;
  }
  .out .on .box {
    background: var(--warn);
    color: #141414;
  }
</style>
