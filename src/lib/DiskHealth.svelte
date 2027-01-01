<script lang="ts">
  /** "Disk Sağlığı": each disk that says something of itself, in plain words; the worst that can come of it is a hint to back up. */
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import type { Health } from "./api";
  import { pctText, size } from "./format";
  import type { Key } from "./i18n";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";

  const STATE: Record<Health["state"], { key: Key; tone: string }> = {
    good: { key: "healthGood", tone: "ok" },
    warn: { key: "healthWarn", tone: "warn" },
    bad: { key: "healthBad", tone: "bad" },
    unknown: { key: "healthUnknown", tone: "muted" },
  };
  onMount(() => {
    void store.lookAtDisks();
    const t = setInterval(() => document.visibilityState === "visible" && void store.lookAtDisks(), 10_000);
    return () => clearInterval(t);
  });
  const number = (n: number) => n.toLocaleString(store.lang);
  const left = (h: Health) => Math.max(0, 100 - (h.used ?? 0));
  function facts(h: Health): string[] {
    const out: string[] = [];
    if (h.temp !== null) out.push(trf("healthTemp", { n: h.temp }));
    if (h.hours) out.push(h.hours < 72 ? trf("healthHours", { n: h.hours }) : trf("healthDays", { n: number(Math.round(h.hours / 24)) }));
    if (h.written) out.push(trf("healthWritten", { size: size(h.written, store.lang) }));
    return out;
  }
</script>

{#if store.health}
  <section>
    <h3><Icon name="heart" size={15} hued />{tr("healthTitle")}</h3>
    <div class="card all">
      {#each store.health as h (h.number)}
        {const s = $derived(STATE[h.state])}
        <div class="one">
          <span class="ico"><Icon name="disk" size={18} hued /></span>
          <div class="what">
            <p class="name"><b>{h.model}</b><span class="muted">{[h.letters.join(" "), size(h.size, store.lang), h.bus].filter(Boolean).join(" · ")}</span></p>
            {#if facts(h).length}<p class="hint">{facts(h).join(" · ")}</p>{/if}
            {#if h.asleep}<p class="hint">{tr("healthAsleep")}</p>{/if}
            {#each h.notes as n (n.key)}
              <p class={["note", n.state === "bad" ? "tone-bad" : "tone-warn"]}><Icon name="warning" size={14} />{trf(`health_${n.key}` as Key, { n: number(n.n) })}</p>
            {/each}
          </div>
          <div class="side">
            {#if !h.asleep || h.state !== "unknown"}<span class={["badge", s.tone]}>{tr(s.key)}</span>{/if}
            {#if h.used !== null}
              <span class="bar-track" role="img" aria-label={`${tr("healthLife")} ${pctText(left(h), store.lang)}`}><i class={["bar-fill", { full: left(h) <= 20 }]} style:width="{left(h)}%"></i></span>
              <small class="muted">{tr("healthLife")} {pctText(left(h), store.lang)}</small>
            {/if}
          </div>
        </div>
        {#if h.state === "bad"}
          {const win = $derived(store.windowsOn(h))}
          <p class="act"><b>{tr(win ? "healthBackup" : "healthCopy")}</b>{#if win}<button class="btn primary sm" onclick={() => store.backUp(win)}><Icon name="archive" size={13} />{tr("navBackup")}</button>{/if}</p>
        {/if}
      {:else}
        <p class="hint">{tr("healthNone")}</p>
      {/each}
    </div>
  </section>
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
  .all {
    padding: 15px 18px;
    gap: 15px;
  }
  .one {
    display: flex;
    align-items: center;
    gap: 13px;
  }
  .ico {
    flex: none;
    width: 38px;
    height: 38px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    box-shadow: var(--inset-sm);
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .name {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 9px;
  }
  .name span {
    font-size: 12px;
  }
  .side {
    flex: none;
    width: 142px;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
  }
  .side .bar-track {
    width: 100%;
  }
  .badge.bad {
    color: var(--bad-text);
  }
  .side small {
    font-size: 11.5px;
  }
  .act {
    display: flex;
    align-items: center;
    gap: 12px;
  }
</style>
