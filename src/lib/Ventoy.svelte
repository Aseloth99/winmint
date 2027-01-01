<script lang="ts">
  /** The Ventoy drive that is plugged in, and the one button that copies a disc onto it. Nothing on it is erased. */
  import { onMount } from "svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import type { Stick } from "./api";
  import { ago, baseName, localTime, size } from "./format";
  import { store } from "./store.svelte";
  import { tr, trf } from "./tr";

  let {
    iso = "",
    hint = false,
    found = $bindable([]),
  }: {
    iso?: string;
    /** Say what to do when none is plugged in. */
    hint?: boolean;
    found?: Stick[];
  } = $props();

  /** The drive whose file of the same name is asked about. */
  let asked = $state.raw<Stick | null>(null);
  let n = 0;
  let asking = false;
  /** The disc the answers are about. */
  let answered = $state.raw<string | null>(null);
  async function look() {
    const mine = ++n;
    const about = iso;
    asking = true;
    const l = await store.cmd<Stick[]>("sticks", { iso: iso || null });
    if (mine !== n) return;
    asking = false;
    if (!l) return;
    found = l;
    answered = about;
    // (pulled out, filled up or changed meanwhile: what was asked is no longer so, and nothing changes under the pointer)
    const was = asked;
    const same = (s: Stick) => s.number === was?.number && s.mark === was.mark && s.fit === was.fit && s.old?.size === was.old?.size && s.old?.when === was.old?.when;
    if (was && !l.some(same)) asked = null;
  }
  $effect(() => {
    void iso;
    asked = null;
    void look();
  });
  // a drive that is plugged in shows up by itself
  onMount(() => {
    const t = setInterval(() => document.visibilityState === "visible" && !store.running && !asking && void look(), 3000);
    return () => clearInterval(t);
  });

  function copy(s: Stick, same: "ask" | "replace" | "replaceFirst" | "both") {
    asked = null;
    void store.start({ job: "ventoy", ask: { iso, stick: { number: s.number, mark: s.mark }, same } });
  }
  const can = (s: Stick) => !!iso && answered === iso && (s.fit === "yes" || s.fit === "replacing");
  function why(s: Stick): string {
    if (answered !== iso) return tr(iso ? "ventoyText" : "pickIso");
    if (s.fit === "here") return tr("ventoyHere");
    if (s.fit === "gone") return tr("ventoyGone");
    if (s.fit === "fat") return tr("ventoyFat");
    if (s.fit === "no") return trf("ventoyNo", { need: size(s.need ?? 0, store.lang) });
    return tr(iso ? "ventoyText" : "pickIso");
  }
</script>

{#if found.length}
  <section class="card">
    <h3 class="card-title"><Icon name="usb" size={15} hued />{tr("ventoyTitle")}</h3>
    {#each found as s (s.number)}
      <div class="stick">
        <span class="ico"><Icon name="usb" size={18} hued /></span>
        <div class="what">
          <p><b>{s.drive.letter} {s.drive.label}</b> <span class="muted">{s.model} · {trf("ventoyOn", { free: size(s.drive.free, store.lang) })}</span></p>
          <p class={["hint", { "tone-warn": answered === iso && ["no", "fat", "gone"].includes(s.fit ?? "") }]}>{why(s)}</p>
        </div>
        {#if s.fit !== "here" || answered !== iso}
          <button class="btn primary" disabled={!can(s) || store.running} onclick={() => (s.old ? (asked = s) : copy(s, "ask"))}><Icon name="copy" size={15} />{tr("ventoyGo")}</button>
        {/if}
      </div>
    {/each}
  </section>
{:else if hint}
  <p class="hint plug"><Icon name="usb" size={14} />{tr("ventoyPlug")}</p>
{/if}

{#if asked?.old}
  {const s = $derived(asked)}
  {const old = $derived(asked.old!)}
  <Dialog title={tr("ventoySame")} icon="usb" onClose={() => (asked = null)}>
    <p>{trf("ventoySameText", { name: baseName(iso), size: size(old.size, store.lang), when: ago(localTime(old.when), store.lang) })}</p>
    <p class="hint">{tr(s.fit === "replacing" ? "ventoySameFirst" : "ventoySameAfter")}</p>
    {#snippet actions()}
      <button class="btn" onclick={() => (asked = null)}>{tr("cancel")}</button>
      {#if s.fit === "yes"}<button class="btn" onclick={() => copy(s, "both")}>{tr("ventoyBoth")}</button>{/if}
      <button class="btn primary" onclick={() => copy(s, s.fit === "replacing" ? "replaceFirst" : "replace")}>{tr("ventoyReplace")}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .stick {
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
    gap: 3px;
  }
  .plug {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 4px;
  }
</style>
