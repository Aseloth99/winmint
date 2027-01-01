<script lang="ts">
  /** The three pages of care: Windows' own tools as tiles, one button each (catalog.ts CARE). */
  import Dialog from "./Dialog.svelte";
  import DiskHealth from "./DiskHealth.svelte";
  import Head from "./Head.svelte";
  import Icon from "./Icon.svelte";
  import type { Care } from "./api";
  import { CARE, type CarePage, type Tool } from "./catalog";
  import { when } from "./format";
  import type { Key } from "./i18n";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";

  let { page }: { page: CarePage } = $props();
  const HEAD: Record<CarePage, { icon: string; title: Key; text: Key }> = {
    repair: { icon: "wrench", title: "navRepair", text: "headRepair" },
    update: { icon: "refresh", title: "navUpdate", text: "headUpdate" },
    security: { icon: "shield", title: "navSecurity", text: "headSecurity" },
  };
  const pc = $derived(store.pc!);
  const now = $derived(pc.now);
  /** The Windows the repairs work on. */
  const at = $derived(store.source || pc.system);

  let asked = $state.raw<Tool | null>(null);
  let pausing = $state(false);
  let days = $state(35);
  const SPANS: { days: number; key: Key }[] = [
    { days: 7, key: "week" },
    { days: 30, key: "month" },
    { days: 90, key: "months3" },
    { days: 365, key: "year" },
  ];

  const run = (ask: Care) => store.start({ job: "care", ask });
  function label(x: Tool): Key {
    if (x.id === "pause" && now.pausedUntil) return "careResume";
    if (x.id === "fastStart") return now.fastStart ? "careTurnOff" : "careTurnOn";
    return x.instead?.(now)?.button ?? x.button;
  }
  const mark = (x: Tool) => x.mark?.(now) ?? null;
  const opens = (x: Tool) => x.instead?.(now)?.opens ?? x.opens;
  async function press(x: Tool) {
    const page = opens(x);
    if (page) return void store.cmd("open_tool", { id: page });
    if (x.id === "pause") {
      if (now.pausedUntil) return void run({ do: "updatePause", days: 0 });
      days = 30;
      pausing = true;
      return;
    }
    if (x.id === "fastStart") return void run({ do: "fastStart", on: !now.fastStart });
    if (x.ask) return void (asked = x);
    if (x.folder) {
      const f = await store.cmd<string | null>("pick_folder", { purpose: x.folder });
      if (f && x.care) void run(x.care(f));
      return;
    }
    if (x.care) void run(x.care(at));
  }
</script>

<Head icon={HEAD[page].icon} title={tr(HEAD[page].title)} text={tr(HEAD[page].text)} />
{#if page === "repair" && store.windows.length > 1}
  <div class="which">
    <span class="muted">{tr("careWhich")}</span>
    <div class="seg">
      {#each store.windows as w (w.letter)}
        <button class={{ on: at === w.letter }} onclick={() => (store.source = w.letter)}>{w.letter === pc.system ? trf("careThis", { drive: w.letter }) : trf("careOther", { drive: w.letter, label: w.label })}</button>
      {/each}
    </div>
  </div>
  {#if at !== pc.system}<p class="hint">{tr("careOtherHint")}</p>{/if}
{/if}
{#if page === "repair"}<DiskHealth />{/if}
{#each CARE[page] as g (g.title)}
  <section>
    <h3><Icon name={g.icon} size={15} hued />{tr(g.title)}</h3>
    <div class="tiles">
      {#each g.tools.filter((x) => !x.hidden?.(pc)) as x (x.id)}
        {const m = $derived(mark(x))}
        {const off = $derived(at !== pc.system && !x.anyWindows && page === "repair" && !opens(x))}
        <article class="card">
          <div class="top">
            <span class="ico"><Icon name={x.icon} size={18} hued /></span>
            <b>{tr(x.title)}</b>
            {#if m}<span class={["badge", m.tone]}>{m.key === "markPaused" && now.pausedUntil ? trf("markPausedUntil", { date: when(now.pausedUntil, store.lang, false) }) : tr(m.key)}</span>{/if}
          </div>
          <p>{tr(x.instead?.(now)?.text ?? x.text)}</p>
          <button class="btn sm" disabled={off || (!opens(x) && store.running)} onclick={() => press(x)}>{#if opens(x)}<Icon name="external" size={13} />{/if}{tr(label(x))}</button>
        </article>
      {/each}
    </div>
  </section>
{/each}

{#if asked}
  <Dialog title={tr(asked.title)} icon={asked.icon} onClose={() => (asked = null)}>
    <p>{tr(asked.ask!)}</p>
    {#snippet actions()}
      <button class="btn" onclick={() => (asked = null)}>{tr("cancel")}</button>
      <button
        class="btn primary"
        onclick={() => {
          const x = asked;
          asked = null;
          if (x?.care) void run(x.care(at));
        }}>{tr(asked!.button)}</button
      >
    {/snippet}
  </Dialog>
{/if}
{#if pausing}
  <Dialog title={tr("carePause")} icon="pause" onClose={() => (pausing = false)}>
    <p>{tr("pauseFor")}</p>
    <div><div class="seg">{#each SPANS as s (s.days)}<button class={{ on: days === s.days }} onclick={() => (days = s.days)}>{tr(s.key)}</button>{/each}</div></div>
    <p class="hint">{trf("pausedText", { date: when(new Date(Date.now() + days * 86_400_000).toISOString().slice(0, 19), store.lang, false) })}</p>
    {#snippet actions()}
      <button class="btn" onclick={() => (pausing = false)}>{tr("cancel")}</button>
      <button class="btn primary" onclick={() => ((pausing = false), void run({ do: "updatePause", days }))}>{tr("carePauseGo")}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 4px;
    font-size: 12.5px;
    font-weight: 650;
    color: var(--muted);
  }
  .which {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(262px, 1fr));
    gap: 16px;
  }
  article.card {
    padding: 14px 16px;
    gap: 9px;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 11px;
  }
  .top b {
    flex: 1;
    min-width: 0;
    font-weight: 650;
    font-size: 13.5px;
  }
  .ico {
    flex: none;
    width: 34px;
    height: 34px;
    border-radius: 11px;
    display: grid;
    place-items: center;
    box-shadow: var(--inset-sm);
  }
  p {
    flex: 1;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--muted);
  }
  article .btn {
    align-self: flex-start;
  }
</style>
