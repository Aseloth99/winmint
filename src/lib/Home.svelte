<script lang="ts">
  /** "Genel Bakış": this computer, the last backup, what needs a look, the four things one comes for, what was done. */
  import Icon from "./Icon.svelte";
  import LogDialog from "./LogDialog.svelte";
  import type { Past, Point } from "./api";
  import { ago, daysSince, size, when } from "./format";
  import type { Key } from "./i18n";
  import { store, type Page } from "./store.svelte";
  import { tip } from "./tip.svelte";
  import { tr, trf } from "./tr";

  const pc = $derived(store.pc!);
  const lang = $derived(store.lang);

  /** The newest point of this computer. */
  const last = $derived.by(() => {
    let best: { path: string; size: number; point: Point } | null = null;
    for (const f of store.found ?? []) for (const p of f.points) if (p.computer === pc.model && (!best || p.date > best.point.date)) best = { path: f.path, size: f.size, point: p };
    return best;
  });
  const old = $derived(last ? daysSince(last.point.date) > 30 : false);

  interface Look {
    icon: string;
    tone: "warn" | "bad" | "info";
    title: string;
    text: string;
    go?: () => void;
    label?: Key;
  }
  const looks = $derived.by((): Look[] => {
    const out: Look[] = [];
    const n = pc.now;
    if (pc.left && !store.running) out.push({ icon: "warning", tone: "bad", title: tr("leftTitle"), text: tr("leftText"), go: () => void store.start({ job: "tidy" }), label: "leftGo" });
    for (const h of store.health ?? []) {
      const drives = h.letters.join(", ");
      const win = store.windowsOn(h);
      // (only a disk with a Windows on it can be backed up here; the files of another one have to be copied)
      const bad = drives ? trf(win ? "healthLookText" : "healthLookCopy", { drives }) : tr("healthCopy");
      // (being warm passes by itself, and a few old reading errors are no news every day)
      const note = h.notes.find((x) => x.key !== "hot" && x.key !== "errors");
      if (h.state === "bad") out.push({ icon: "heart", tone: "bad", title: trf("healthLook", { name: h.model }), text: bad, go: () => (win ? store.backUp(win) : store.go("repair")), label: win ? "navBackup" : "look" });
      else if (note) out.push({ icon: "heart", tone: "warn", title: trf("healthLookWarn", { name: h.model }), text: trf(`health_${note.key}`, { n: note.n }), go: () => store.go("repair"), label: "look" });
    }
    if (n.restartPending) out.push({ icon: "power", tone: "warn", title: tr("restartTitle"), text: tr("restartText") });
    if (!n.defender) out.push({ icon: "shield", tone: "warn", title: tr("defenderTitle"), text: tr("defenderText"), go: () => store.go("security"), label: "look" });
    if (n.pausedUntil) out.push({ icon: "pause", tone: "info", title: tr("pausedTitle"), text: trf("pausedText", { date: when(n.pausedUntil, lang, false) }), go: () => store.go("update"), label: "look" });
    else if (n.updatesOff) out.push({ icon: "pause", tone: "warn", title: tr("updatesOffTitle"), text: tr("updatesOffText"), go: () => store.go("update"), label: "look" });
    for (const d of pc.drives) {
      if (d.windows && d.free < Math.max(d.size * 0.07, 8 * 1024 ** 3)) out.push({ icon: "disk", tone: "warn", title: trf("roomTitle", { drive: d.letter }), text: trf("roomText", { free: size(d.free, lang) }), go: () => store.go("repair"), label: "look" });
    }
    return out;
  });

  const WAYS: { icon: string; title: Key; text: Key; page: Page; iso?: boolean }[] = [
    { icon: "disc", title: "goBackup", text: "goBackupText", page: "backup", iso: true },
    { icon: "disk", title: "goMove", text: "goMoveText", page: "restore" },
    { icon: "sparkle", title: "goClean", text: "goCleanText", page: "clean" },
    { icon: "wrench", title: "goRepair", text: "goRepairText", page: "repair" },
  ];
  const PAST_ICON: Record<Past["job"], string> = { backup: "archive", clean: "disc", deploy: "disk", usb: "usb", ventoy: "usb", peek: "eye", care: "wrench", tidy: "eraser" };
  const HOW = { done: "check", warned: "warning", failed: "x", stopped: "stop" } as const;
  const past = $derived(store.app?.past.slice(0, 6) ?? []);
  /** The earlier job whose details are open. */
  let detail = $state.raw<Past | null>(null);
  /** What stands under a job: the first line of its answer. */
  const first = (text: string) => text.split("\n")[0];
</script>

<div class="top">
  <section class="card me">
    <span class="pcico"><Icon name={pc.now.battery ? "laptop" : "monitor"} size={26} hued /></span>
    <div class="who">
      <h2>{pc.model}</h2>
      <p>{pc.windows.name} {pc.windows.release} <span class="muted">· {pc.windows.build}</span></p>
    </div>
    <ul>
      {#each pc.drives as d (d.letter)}
        {const used = $derived(1 - d.free / Math.max(1, d.size))}
        <li>
          <span class="dn"><b>{d.letter}</b><small>{d.label}</small></span>
          <span class="bar-track"><i class={["bar-fill", { full: used > 0.93 }]} style:width="{used * 100}%"></i></span>
          <small class="num">{trf("freeOf", { free: size(d.free, lang), size: size(d.size, lang) })}</small>
        </li>
      {/each}
    </ul>
    {#if !looks.length}
      <p class="fine"><Icon name="check" size={15} /><b>{tr("homeFine")}</b><span class="muted">{tr("homeFineText")}</span></p>
    {/if}
  </section>

  <section class="card last">
    <h3 class="card-title"><Icon name="history" size={15} hued />{tr("homeBackup")}</h3>
    {#if store.found === null}
      <div class="grow center"><span class="spin"></span></div>
    {:else if last}
      <div class="grow">
        <p class="big">{ago(last.point.date, lang)}</p>
        <p class="nm">{last.point.name}</p>
        <p class="hint" {@attach tip(() => last?.path)}>{size(last.size, lang)} · {last.path.split("\\").at(-1)}</p>
        <p class={["state", old ? "tone-warn" : "tone-ok"]}><Icon name={old ? "clock" : "check"} size={14} />{tr(old ? "homeOld" : "homeGood")}</p>
      </div>
    {:else}
      <div class="grow">
        <p class="big">{tr("homeNone")}</p>
        <p class="hint">{tr("homeNoneText")}</p>
      </div>
    {/if}
    <div class="acts">
      <button class="btn primary" onclick={() => store.go("backup")}><Icon name="archive" size={15} />{tr("navBackup")}</button>
      {#if store.found?.length}<button class="btn" onclick={() => store.go("restore")}>{tr("navRestore")}</button>{/if}
    </div>
  </section>
</div>

<section class="ways" aria-label={tr("homeShortcuts")}>
  {#each WAYS as w (w.page)}
    <button class="way" onclick={() => (w.iso && store.app?.canDisc && store.setBackup({ make: "disc" }), store.go(w.page))}>
      <span class="wico"><Icon name={w.icon} size={20} hued /></span>
      <b>{tr(w.title)}</b>
      <small>{tr(w.text)}</small>
    </button>
  {/each}
</section>

<div class={["low", { both: looks.length }]}>
  {#if looks.length}
    <section class="card">
      <h3 class="card-title"><Icon name="info" size={15} hued />{tr("homeState")}</h3>
      {#each looks as l (l.title)}
        <div class="look">
          <span class="lico {l.tone}"><Icon name={l.icon} size={16} /></span>
          <div><b>{l.title}</b><small>{l.text}</small></div>
          {#if l.go && l.label}<button class="btn sm" onclick={l.go}>{tr(l.label)}</button>{/if}
        </div>
      {/each}
    </section>
  {/if}

  <section class="card">
    <h3 class="card-title"><Icon name="clock" size={15} hued />{tr("homePast")}</h3>
    <div class="past">
      {#each past as p (p.when + p.title)}
        <div class="look">
          <span class="lico"><Icon name={PAST_ICON[p.job]} size={16} hued /></span>
          <div>
            <b>{p.title}</b>
            <small class={["one", { bad: p.how === "failed" }]} {@attach tip(() => p.text || undefined)}><Icon name={HOW[p.how]} size={11} /> {ago(p.when, lang)}{p.how === "failed" || p.how === "warned" ? ` · ${first(p.text)}` : ""}</small>
          </div>
          {#if p.log}<button class="icon-btn sm" aria-label={tr("showDetails")} {@attach tip(() => tr("showDetails"))} aria-haspopup="dialog" onclick={() => (detail = p)}><Icon name="list" size={14} /></button>{/if}
          {#if p.path && p.how !== "failed"}<button class="icon-btn sm" aria-label={tr("showInFolder")} {@attach tip(() => tr("showInFolder"))} onclick={() => store.cmd("show_file", { path: p.path })}><Icon name="folder" size={14} /></button>{/if}
        </div>
      {:else}
        <p class="hint pad">{tr("homePastNone")}</p>
      {/each}
    </div>
  </section>
</div>
{#if detail}<LogDialog job={detail} onClose={() => (detail = null)} />{/if}

<style>
  .top {
    display: grid;
    grid-template-columns: minmax(0, 1.12fr) minmax(0, 1fr);
    gap: 18px;
  }
  .me {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    grid-template-rows: auto 1fr auto;
    gap: 14px;
  }
  .fine {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--ok-text);
  }
  .fine b {
    white-space: nowrap;
  }
  .pcico {
    width: 52px;
    height: 52px;
    border-radius: 17px;
    display: grid;
    place-items: center;
    box-shadow: var(--raised-sm);
  }
  .who {
    align-self: center;
    min-width: 0;
  }
  h2 {
    font-size: 18px;
    font-weight: 680;
    letter-spacing: -0.01em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .who p {
    margin-top: 2px;
  }
  ul {
    grid-column: 1 / -1;
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 11px;
    max-height: 132px;
    overflow-y: auto;
  }
  li {
    display: grid;
    grid-template-columns: 118px minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px;
  }
  .dn {
    display: flex;
    align-items: baseline;
    gap: 7px;
    min-width: 0;
  }
  .dn small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    font-size: 12px;
    color: var(--muted);
  }
  .num {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }
  .full {
    background: var(--bad);
  }
  .last {
    min-height: 206px;
  }
  .grow {
    flex: 1;
  }
  .center {
    display: grid;
    place-items: center;
  }
  .big {
    font-size: 21px;
    font-weight: 680;
    letter-spacing: -0.01em;
  }
  .nm {
    font-weight: 600;
    margin: 3px 0 1px;
  }
  .state {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    margin-top: 9px;
    font-size: 12.5px;
    line-height: 1.4;
  }
  .state :global(svg) {
    flex: none;
    margin-top: 1.5px;
  }
  .acts {
    display: flex;
    gap: 10px;
  }
  .ways {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 16px;
  }
  .way {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    padding: 14px 15px;
    border-radius: 16px;
    box-shadow: var(--raised-sm);
    text-align: left;
    transition: box-shadow 0.15s;
  }
  .way:hover b {
    color: var(--accent-text);
  }
  .way:active {
    box-shadow: var(--inset-sm);
  }
  .way b {
    font-weight: 650;
    transition: color 0.15s;
  }
  .way small {
    line-height: 1.35;
  }
  .wico {
    display: grid;
    margin-bottom: 6px;
  }
  .low {
    display: grid;
    gap: 18px;
    align-items: start;
  }
  .low.both {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .past {
    display: grid;
    gap: 10px 34px;
  }
  .low:not(.both) .past {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .look {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 40px;
  }
  .look > div {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .look b {
    font-weight: 600;
  }
  .look small {
    line-height: 1.4;
  }
  .one {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .one.bad {
    color: var(--bad-text);
  }
  .one :global(svg) {
    vertical-align: -1px;
  }
  .lico {
    flex: none;
    width: 34px;
    height: 34px;
    border-radius: 11px;
    display: grid;
    place-items: center;
    box-shadow: var(--inset-sm);
  }
  .lico.warn {
    color: var(--warn-text);
  }
  .lico.bad {
    color: var(--bad-text);
  }
  .lico.info {
    color: var(--accent-text);
  }
  .icon-btn.sm {
    width: 28px;
    height: 28px;
    border-radius: 9px;
  }
  .pad {
    padding: 6px 0;
  }
  @container page (max-width: 760px) {
    .top,
    .low.both,
    .low:not(.both) .past {
      grid-template-columns: minmax(0, 1fr);
    }
    .ways {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
