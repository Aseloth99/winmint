<script module lang="ts">
  import { Pace } from "./asks";

  /** (goes on when the page is left and opened again) */
  const pace = new Pace();
</script>

<script lang="ts">
  /** The job: how far it is, its steps, the details for whoever wants them, and at the end what became of it. */
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import Ventoy from "./Ventoy.svelte";
  import type { StepState, Stick } from "./api";
  import { clock, duration, pctText } from "./format";
  import type { Key } from "./i18n";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";

  const j = $derived(store.job);
  let now = $state(performance.now());
  onMount(() => {
    const t = setInterval(() => (now = performance.now()), 1000);
    return () => clearInterval(t);
  });
  const ms = $derived(j ? j.ms + (j.running ? Math.max(0, now - store.jobAt) : 0) : 0);
  const rest = $derived(j?.running && !j.stopping && !j.ready ? pace.left(j.percent, ms) : null);
  const step = $derived(j?.steps.find((s) => s.state === "running") ?? null);
  const END: Record<"done" | "warned" | "failed" | "stopped", { key: Key; icon: string; tone: string }> = {
    done: { key: "jobDone", icon: "check", tone: "ok" },
    warned: { key: "jobWarned", icon: "info", tone: "warn" },
    failed: { key: "jobFailed", icon: "x", tone: "bad" },
    stopped: { key: "jobStopped", icon: "stop", tone: "" },
  };
  const end = $derived(j?.how ? END[j.how] : null);
  const STEP: Record<StepState, string> = { waiting: "", running: "", done: "check", warned: "warning", failed: "x" };
  const iso = $derived(j?.job !== "ventoy" && !!j?.path && /\.iso$/i.test(j.path));
  let sticks = $state.raw<Stick[]>([]);
  const good = $derived(j?.how === "done" || j?.how === "warned");
  const bootHow = $derived<Key | null>(!good ? null : j?.job === "usb" ? "bootFromUsb" : j?.job === "ventoy" ? "bootFromVentoy" : !iso ? null : sticks.some((s) => s.fit === "here") ? "bootFromVentoy" : sticks.some((s) => s.fit === "yes" || s.fit === "replacing") ? "bootFromIsoThen" : "bootFromIso");

  // ---- the details: asked for only while they are open
  let open = $state(false);
  let lines = $state.raw<string[]>([]);
  let next = 0;
  let id = 0;
  let box = $state<HTMLElement>();
  async function more() {
    if (!j) return;
    if (id !== j.id) [id, next, lines] = [j.id, 0, []];
    const got = await store.cmd<[number, string[]]>("job_lines", { since: next });
    if (!got) return;
    const [from, fresh] = got;
    next = from + fresh.length;
    if (!fresh.length) return;
    const atEnd = !box || box.scrollHeight - box.scrollTop - box.clientHeight < 40;
    lines = [...lines, ...fresh].slice(-1500);
    if (atEnd) requestAnimationFrame(() => box?.scrollTo(0, box.scrollHeight));
  }
  $effect(() => {
    if (!open) return;
    void [j?.id, j?.running];
    void more();
    const t = setInterval(() => void more(), 900);
    return () => clearInterval(t);
  });
  async function copy() {
    await navigator.clipboard.writeText(lines.join("\r\n"));
    store.say("success", "copied", { ms: 1800 });
  }
  function toUsb() {
    store.usbIso = j!.path!;
    void store.closeJob().then(() => store.go("usb"));
  }
  const R = 52;
  const ROUND = 2 * Math.PI * R;
</script>

{#if !j}
  <div class="empty"><span class="spin"></span></div>
{:else}
  <section class="card main">
    <div class={["ring", end?.tone]}>
      <svg viewBox="0 0 120 120" aria-hidden="true">
        <circle class="bed" cx="60" cy="60" r={R} />
        <circle class="run" cx="60" cy="60" r={R} stroke-dasharray={ROUND} stroke-dashoffset={ROUND * (1 - (end && j.how !== "stopped" && j.how !== "failed" ? 100 : j.percent) / 100)} />
      </svg>
      <span class="in">
        {#if end}<Icon name={end.icon} size={38} />{:else if j.asking}<Icon name="shield" size={34} />{:else if j.ready}<Icon name="folder" size={34} />{:else}<b>{pctText(Math.floor(j.percent), store.lang)}</b>{/if}
      </span>
    </div>
    <div class="say">
      <h2>{j.title}</h2>
      {#if end}
        <p class="how tone-{end.tone || 'muted'}">{tr(end.key)}</p>
        {#if j.text}<p class="text">{j.text}</p>{/if}
        {#if bootHow}<p class="hint">{tr(bootHow)}</p>{/if}
        {#if good && j.job === "backup"}<p class="hint">{tr("backupTry")}</p>{/if}
        <p class="hint">{trf("jobTook", { time: duration(j.ms / 1000, store.lang) })}</p>
      {:else if j.asking}
        <p class="how">{tr("jobAsking")}</p>
        <p class="text">{tr("jobAskingText")}</p>
      {:else if j.ready}
        <p class="how">{step?.name ?? ""}</p>
        <p class="text">{step?.note || j.ready}</p>
      {:else}
        <p class="how">{j.stopping ? tr("jobStopping") : (step?.name ?? "…")}</p>
        {#if step?.note && !j.stopping}<p class="text">{step.note}</p>{/if}
        <p class="hint">{trf("jobElapsed", { time: clock(ms) })}{#if rest !== null}&nbsp; · &nbsp;{trf("jobLeft", { time: duration(rest / 1000, store.lang) })}{/if}</p>
      {/if}
      <div class="acts">
        {#if end}
          <button class="btn primary" onclick={() => store.closeJob()}>{tr("jobBack")}</button>
          {#if j.path}<button class="btn" onclick={() => store.cmd("show_file", { path: j.path })}><Icon name="folder" size={15} />{tr("jobShow")}</button>{/if}
          {#if iso && j.how !== "failed"}<button class="btn" onclick={toUsb}><Icon name="usb" size={15} />{tr("jobToUsb")}</button>{/if}
        {:else if j.ready}
          <button class="btn primary" onclick={() => store.cmd("open_folder", { path: j.ready })}><Icon name="folder" size={15} />{tr("openFolder")}</button>
          <button class="btn" disabled={j.stopping} onclick={() => store.cmd("stop_job")}>{tr("jobClosePeek")}</button>
        {:else if !j.asking}
          <button class="btn" disabled={j.stopping} onclick={() => (store.panel = { kind: "stop" })}><Icon name="stop" size={14} />{tr("jobStop")}</button>
        {/if}
      </div>
    </div>
  </section>

  {#if iso && good}<Ventoy iso={j.path!} hint bind:found={sticks} />{/if}

  {#if j.steps.length}
    <section class="card">
      <h3 class="card-title"><Icon name="list" size={15} hued />{tr("jobSteps")}</h3>
      <ol>
        {#each j.steps as s, i (i)}
          <li class={s.state}>
            <span class="mark">{#if s.state === "running"}<span class="spin"></span>{:else if STEP[s.state]}<Icon name={STEP[s.state]} size={13} />{/if}</span>
            <span class="nm">{s.name}</span>
            {#if s.note && s.state !== "running"}<small>{s.note}</small>{/if}
          </li>
        {/each}
      </ol>
    </section>
  {/if}

  <section class="card details">
    <header>
      <button class="fold" aria-expanded={open} onclick={() => (open = !open)}><Icon name={open ? "up" : "down"} size={14} />{tr("jobDetails")}</button>
      {#if open && lines.length}<button class="btn sm" onclick={copy}><Icon name="copy" size={13} />{tr("copyDetails")}</button>{/if}
    </header>
    {#if open}<div class="well mono log" bind:this={box}>{lines.join("\n") || "…"}</div>{/if}
  </section>
  {#if j.running && !j.asking && !j.ready}<p class="hint foot">{tr("jobHide")}</p>{/if}
{/if}

<style>
  .main {
    flex-direction: row;
    align-items: center;
    gap: 26px;
    padding: 24px 26px;
  }
  .ring {
    position: relative;
    flex: none;
    width: 132px;
    height: 132px;
    border-radius: 50%;
    box-shadow: var(--raised-sm);
    color: var(--accent-text);
  }
  svg {
    width: 100%;
    height: 100%;
    rotate: -90deg;
  }
  circle {
    fill: none;
    stroke-width: 9;
    stroke-linecap: round;
  }
  .bed {
    stroke: color-mix(in srgb, var(--text) 9%, transparent);
  }
  .run {
    stroke: var(--accent);
    transition: stroke-dashoffset 0.5s ease-out;
  }
  .in {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
  }
  .in b {
    font-size: 25px;
    font-weight: 700;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }
  .in :global(svg) {
    width: auto;
    height: auto;
    rotate: none;
  }
  .ring.ok {
    color: var(--ok-text);
  }
  .ring.ok .run {
    stroke: var(--ok);
  }
  .ring.warn {
    color: var(--warn-text);
  }
  .ring.warn .run {
    stroke: var(--warn);
  }
  .ring.bad {
    color: var(--bad-text);
  }
  .ring.bad .run {
    stroke: var(--bad);
  }
  .say {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  h2 {
    font-size: 19px;
    font-weight: 680;
    letter-spacing: -0.01em;
  }
  .how {
    font-size: 14px;
    font-weight: 600;
  }
  .text {
    line-height: 1.5;
    white-space: pre-line;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }
  .hint {
    font-variant-numeric: tabular-nums;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 9px;
  }
  ol {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  li {
    display: grid;
    grid-template-columns: 24px minmax(0, 1fr);
    align-items: center;
    column-gap: 10px;
  }
  li.waiting {
    color: var(--muted);
  }
  li.running .nm {
    font-weight: 650;
  }
  .mark {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    box-shadow: var(--inset-sm);
  }
  li.done .mark {
    color: var(--ok-text);
  }
  li.warned .mark {
    color: var(--warn-text);
  }
  li.failed .mark {
    color: var(--bad-text);
  }
  li small {
    grid-column: 2;
    font-size: 12px;
    line-height: 1.45;
    color: var(--muted);
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }
  .details {
    padding: 10px 14px;
  }
  .details header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    min-height: 28px;
  }
  .fold {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 4px;
    background: transparent;
    font-weight: 600;
    color: var(--muted);
  }
  .fold:hover {
    color: var(--text);
  }
  .log {
    height: 230px;
    overflow: auto;
    font-size: 11.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }
  .foot {
    text-align: center;
  }
</style>
