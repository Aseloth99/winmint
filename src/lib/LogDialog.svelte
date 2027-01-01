<script lang="ts">
  /** The details of an earlier job, in the window itself: how it ended and every line it wrote. */
  import { onMount } from "svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import type { Past } from "./api";
  import { duration, when } from "./format";
  import type { Key } from "./i18n";
  import { store } from "./store.svelte";
  import { tr } from "./tr";

  let { job, onClose }: { job: Past; onClose: () => void } = $props();
  const HOW: Record<Past["how"], { key: Key; icon: string; tone: string }> = {
    done: { key: "jobDone", icon: "check", tone: "ok" },
    warned: { key: "jobWarned", icon: "warning", tone: "warn" },
    failed: { key: "jobFailed", icon: "x", tone: "bad" },
    stopped: { key: "jobStopped", icon: "stop", tone: "" },
  };
  const how = $derived(HOW[job.how]);
  const facts = $derived([when(job.when, store.lang), job.ms >= 1000 ? duration(job.ms / 1000, store.lang) : ""].filter(Boolean).join(" · "));

  let text = $state<string | null>(null);
  let box = $state<HTMLElement>();
  onMount(async () => {
    const got = await store.cmd<string>("read_log", { name: job.log });
    // (the file is gone: said already)
    if (got === undefined || got === null) return onClose();
    text = got;
    // what went wrong stands at the end
    if (job.how === "failed") requestAnimationFrame(() => box?.scrollTo(0, box.scrollHeight));
  });
  async function copy() {
    await navigator.clipboard.writeText(text ?? "");
    store.say("success", "copied", { ms: 1800 });
  }
</script>

<Dialog title={job.title} icon="list" size="big" {onClose}>
  <p class="facts"><span class={["badge", how.tone]}><Icon name={how.icon} size={11} />{tr(how.key)}</span><span class="muted">{facts}</span></p>
  {#if job.text}<p class="said">{job.text}</p>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (the keyboard scrolls it) -->
  <div class="well mono log" role="region" aria-label={tr("showDetails")} tabindex="0" bind:this={box}>{text ?? "…"}</div>
  {#snippet actions()}
    {#if job.path && job.how !== "failed"}<button class="btn" onclick={() => store.cmd("show_file", { path: job.path })}><Icon name="folder" size={14} />{tr("showInFolder")}</button>{/if}
    <button class="btn" disabled={!text} onclick={copy}><Icon name="copy" size={14} />{tr("copyDetails")}</button>
    <button class="btn primary" onclick={onClose}>{tr("close")}</button>
  {/snippet}
</Dialog>

<style>
  .facts {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .facts .badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .said {
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  .log {
    min-height: 130px;
    max-height: min(46vh, 420px);
    overflow: auto;
    font-size: 11.5px;
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }
</style>
