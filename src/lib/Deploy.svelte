<script lang="ts">
  /** "Diske Kur": first the disk, then one last look at what is on it. */
  import Dialog from "./Dialog.svelte";
  import DiskPick from "./DiskPick.svelte";
  import Drivers from "./Drivers.svelte";
  import Erase from "./Erase.svelte";
  import Icon from "./Icon.svelte";
  import Switch from "./Switch.svelte";
  import type { Disk, Found, Point } from "./api";
  import { goodComputer } from "./asks";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";

  let { file, point, onClose }: { file: Found; point: Point; onClose: () => void } = $props();
  let disk = $state.raw<Disk | null>(null);
  let step = $state<"disk" | "sure">("disk");
  let more = $state(false);
  let computer = $state("");
  let drivers = $state<string[]>([]);
  let sure = $state(false);
  let check = $state(true);
  const elsewhere = $derived(point.computer !== store.pc?.model);
  const nameOk = $derived(!computer.trim() || goodComputer(computer.trim()));

  function makeDisc() {
    onClose();
    store.setBackup({ make: "disc" });
    store.go("backup");
  }
  function go() {
    if (!disk || !sure) return;
    const ask = { image: file.path, index: point.index, disk: { number: disk.number, mark: disk.mark }, computer: computer.trim() || null, drivers: $state.snapshot(drivers), check: check && disk.parts.length > 0 };
    onClose();
    void store.start({ job: "deploy", ask });
  }
</script>

<Dialog title={step === "disk" ? trf("deployTitle", { name: point.name }) : tr("sureTitle")} icon="disk" size="big" backdropCloses={false} {onClose}>
  {#if step === "disk"}
    <p class="hint">{tr("eraseWarn")}</p>
    <DiskPick file={file.path} index={point.index} value={disk} onchange={(d) => (disk = d)} />
    <div class="live well">
      <Icon name="info" size={16} />
      <p>{tr("deployLive")}</p>
      <button class="btn sm" onclick={makeDisc}>{tr("deployMakeDisc")}</button>
    </div>
    <button class="more" aria-expanded={more} onclick={() => (more = !more)}><Icon name={more ? "up" : "down"} size={14} />{tr("moreOptions")}</button>
    {#if more}
      <div class="opts">
        <div class="lbl"><b>{tr("newName")}</b><small class={nameOk ? "" : "tone-bad"}>{nameOk ? tr("newNameHint") : tr("needComputer")}</small></div>
        <input class={["field", { bad: !nameOk }]} bind:value={computer} maxlength="15" spellcheck="false" placeholder={tr("newNameEmpty")} aria-label={tr("newName")} />
      </div>
      <div class="lbl"><b>{tr("drivers")}</b><small>{tr("driversHint")}</small></div>
      <Drivers folders={drivers} onchange={(d) => (drivers = d)} />
    {/if}
  {:else if disk}
    <Erase {disk} bind:sure />
    {#if disk.parts.length}<Switch checked={check} label={tr("checkFirst")} hint={tr("checkFirstHint")} onchange={(v) => (check = v)} />{/if}
    {#if elsewhere}<p class="hint from"><Icon name="info" size={14} />{tr("fromElsewhere")}</p>{/if}
  {/if}
  {#snippet actions()}
    {#if step === "disk"}
      <button class="btn" onclick={onClose}>{tr("cancel")}</button>
      <button class="btn primary" disabled={!disk || !nameOk} onclick={() => ((sure = false), (step = "sure"))}>{tr("next")}</button>
    {:else}
      <button class="btn" onclick={() => (step = "disk")}>{tr("back")}</button>
      <button class="btn danger" disabled={!sure} onclick={go}><Icon name="disk" size={15} />{tr("eraseGo")}</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .live {
    display: flex;
    align-items: center;
    gap: 11px;
  }
  .live p {
    flex: 1;
    font-size: 12.5px;
    line-height: 1.45;
  }
  .live :global(svg) {
    flex: none;
    color: var(--accent-text);
  }
  .from {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .from :global(svg) {
    flex: none;
  }
  .more {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 5px 4px;
    background: transparent;
    color: var(--muted);
    font-weight: 600;
  }
  .more:hover {
    color: var(--text);
  }
  .opts {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .opts .field {
    width: 210px;
  }
  .lbl {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  small {
    font-size: 12px;
    color: var(--muted);
  }
  small.tone-bad {
    color: var(--bad-text);
  }
</style>
