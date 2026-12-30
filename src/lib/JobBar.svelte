<script lang="ts">
  /** At the bottom of the other pages while there is a job: how far it is; a press leads to it. */
  import { fly } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { pctText } from "./format";
  import { store } from "./store.svelte";
  import { tr } from "./tr";

  const j = $derived(store.job!);
  const step = $derived(j.steps.find((s) => s.state === "running")?.name ?? "");
  const ICON = { done: "check", warned: "info", failed: "x", stopped: "stop" } as const;
  const TONE = { done: "ok", warned: "warn", failed: "bad", stopped: "muted" } as const;
  const END = { done: "jobDone", warned: "jobWarned", failed: "jobFailed", stopped: "jobStopped" } as const;
</script>

<button class="bar" aria-label={tr("jobBar")} onclick={() => store.go("job")} transition:fly={{ y: 14, duration: 170 }}>
  <span class="ico tone-{j.how ? TONE[j.how] : ''}">{#if j.how}<Icon name={ICON[j.how]} size={16} />{:else}<span class="spin"></span>{/if}</span>
  <b>{j.title}</b>
  <span class="what">{j.how ? tr(END[j.how]) : j.asking ? tr("jobAsking") : step}</span>
  {#if j.running && !j.ready && !j.asking}
    <span class="bar-track"><i class="bar-fill" style:width="{j.percent}%"></i></span>
    <span class="pct">{pctText(Math.floor(j.percent), store.lang)}</span>
  {/if}
  <Icon name="next" size={14} />
</button>

<style>
  .bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 13px;
    height: 46px;
    margin: 0 20px 16px;
    padding: 0 16px;
    border-radius: 15px;
    box-shadow: var(--raised-sm);
    text-align: left;
  }
  .ico {
    display: grid;
    flex: none;
  }
  b {
    font-weight: 650;
    white-space: nowrap;
  }
  .what {
    flex: 1;
    min-width: 0;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .bar-track {
    flex: none;
    width: 220px;
  }
  .pct {
    min-width: 40px;
    text-align: right;
    font-weight: 650;
    font-variant-numeric: tabular-nums;
  }
</style>
