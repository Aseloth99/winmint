<script lang="ts">
  /** The top of a page: what it is for, in one sentence; `children`: its buttons. */
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  let { icon, title, text, children }: { icon: string; title: string; text: string; children?: Snippet } = $props();
</script>

<header>
  <span class="ico"><Icon name={icon} size={21} hued /></span>
  <div>
    <h2>{title}</h2>
    <p>{text}</p>
  </div>
  {#if children}<span class="right">{@render children()}</span>{/if}
</header>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 2px 2px 0;
  }
  .ico {
    flex: none;
    width: 44px;
    height: 44px;
    border-radius: 14px;
    display: grid;
    place-items: center;
    box-shadow: var(--raised-sm);
  }
  div {
    flex: 1;
    min-width: 0;
  }
  h2 {
    font-size: 18px;
    font-weight: 680;
    letter-spacing: -0.01em;
  }
  p {
    margin-top: 2px;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--muted);
  }
  .right {
    display: flex;
    gap: 10px;
    flex: none;
  }
</style>
