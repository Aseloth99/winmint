<script lang="ts">
  /** Settings: a side menu of four pages; every change applies and is saved at once (store.set). */
  import Icon from "./Icon.svelte";
  import AboutCard from "./AboutCard.svelte";
  import LookCard from "./LookCard.svelte";
  import SettingsFrame from "./SettingsFrame.svelte";
  import Switch from "./Switch.svelte";
  import Dialog from "./Dialog.svelte";
  import UpdateCard from "./UpdateCard.svelte";
  import { update } from "./update.svelte";
  import type { Key } from "./i18n";
  import { store, type Section } from "./store.svelte";
  import { shortPath } from "./format";
  import { tr, trf } from "./tr";

  const app = $derived(store.app!);
  const st = $derived(store.settings!);

  const PAGES: { id: Section; key: Key; icon: string }[] = [
    { id: "general", key: "secGeneral", icon: "gear" },
    { id: "folders", key: "secFolders", icon: "folder" },
    { id: "update", key: "secUpdates", icon: "update" },
    { id: "about", key: "secAbout", icon: "info" },
  ];

  let asking = $state(false);
  function reset() {
    asking = false;
    void store.reset();
  }
  async function addPlace() {
    if (await store.cmd<string | null>("pick_folder", { purpose: "backups" })) await store.lookForBackups();
  }
  async function forget(path: string) {
    await store.cmd("forget_place", { path });
    await store.lookForBackups();
  }

  // ---------------------------------------------------------------- updates

  const checkLine = $derived.by((): { text: string; tone: string } | null => {
    const u = update.status;
    switch (update.check) {
      case "checking":
        return { text: tr("checking"), tone: "" };
      case "upToDate":
        return { text: "✓  " + trf("upToDate", { v: u?.current ?? app.version }), tone: "tone-ok" };
      case "failed":
        return { text: "✕  " + tr("checkFailed"), tone: "tone-bad" };
      case "dev":
        return { text: tr("devBuild"), tone: "" };
      case "offer":
        return u?.offer ? { text: trf("offerFound", { v: u.offer.version }), tone: "tone-ok" } : null;
    }
    if (u?.dev) return { text: tr("devBuild"), tone: "" };
    if (u?.updatedFrom && !u.offer) return { text: "✓  " + trf("updatedNote", { from: u.updatedFrom, to: u.current }), tone: "tone-ok" };
    return null;
  });
</script>

<SettingsFrame pages={PAGES} open={store.section} version="WinMint {app.version}" onopen={(id) => (store.section = id)}>
  {#if store.section === "general"}
    <LookCard look={{ language: st.language, theme: st.theme, design: store.design, accent: store.accent }} shown={store.theme} systemLang={store.systemLang} onpick={(c) => store.set(c)} />
    <section class="card">
      <h3 class="card-title"><Icon name="rocket" size={15} />{tr("groupStart")}</h3>
      <Switch checked={app.autostart} label={tr("startAtLogin")} hint={tr("startAtLoginHint")} onchange={(v) => store.cmd("set_autostart", { enabled: v })} />
      <Switch checked={st.show_notifications} label={tr("showNotifications")} hint={tr("showNotificationsHint")} onchange={(v) => store.set({ show_notifications: v })} />
    </section>
    <section class="card">
      <div class="row">
        <div class="lbl"><b>{tr("groupReset")}</b><small>{tr("resetHint")}</small></div>
        <button class="btn" onclick={() => (asking = true)}><Icon name="undo" size={15} />{tr("resetSettings")}</button>
      </div>
    </section>
  {:else if store.section === "folders"}
    <section class="card">
      <h3 class="card-title"><Icon name="archive" size={15} />{tr("groupPlaces")}</h3>
      <p class="note">{tr("placesHint")}</p>
      {#each app.places as p (p)}
        <div class="row">
          <div class="lbl"><span class="mono path">{shortPath(p, 70)}</span></div>
          <div class="btns">
            <button class="btn sm" onclick={() => store.cmd("open_folder", { path: p })}><Icon name="folder" size={14} />{tr("openFolder")}</button>
            <button class="btn sm" onclick={() => forget(p)}><Icon name="x" size={14} />{tr("remove")}</button>
          </div>
        </div>
      {:else}
        <p class="note pad">{tr("placesNone")}</p>
      {/each}
      <div><button class="btn" onclick={addPlace}><Icon name="plus" size={15} />{tr("addFolder")}</button></div>
    </section>
    <section class="card">
      <h3 class="card-title"><Icon name="file" size={15} />{tr("groupData")}</h3>
      <div class="row">
        <div class="lbl"><b>{tr("aboutData")}</b><small class="mono path">{app.dataDir}</small></div>
        <button class="btn" onclick={() => store.cmd("open_data_folder")}><Icon name="folder" size={15} />{tr("openDataFolder")}</button>
      </div>
    </section>
  {:else if store.section === "update"}
    {#if update.offer}
      <UpdateCard leave={() => store.go("home")} />
    {/if}
    <section class="card">
      <h3 class="card-title"><Icon name="update" size={15} />{tr("groupUpdates")}</h3>
      <div class="row">
        <div class="lbl">
          <b>{trf("aboutVersion", { v: update.status?.current ?? app.version })}</b>
          {#if checkLine}<small class={checkLine.tone}>{checkLine.text}</small>{/if}
        </div>
        <button class="btn" disabled={update.check === "checking"} onclick={() => update.checkNow()}>
          {#if update.check === "checking"}<span class="spin" aria-hidden="true"></span>{:else}<Icon name="refresh" size={15} />{/if}
          {update.check === "checking" ? tr("checking") : tr("checkUpdates")}
        </button>
      </div>
      <Switch checked={st.auto_update_check} label={tr("autoCheck")} hint={tr("autoCheckHint")} onchange={(v) => store.set({ auto_update_check: v })} />
      <Switch checked={st.auto_update_install} disabled={!st.auto_update_check} label={tr("autoInstall")} hint={tr("autoInstallHint")} onchange={(v) => store.set({ auto_update_install: v })} />
    </section>
  {:else}
    <AboutCard name="WinMint" icon="logo" version={app.version} />
  {/if}
</SettingsFrame>

{#if asking}
  <Dialog title={tr("resetSettings")} icon="undo" onClose={() => (asking = false)}>
    <p>{tr("resetAsk")}</p>
    <p class="hint">{tr("resetHint")}</p>
    {#snippet actions()}
      <button class="btn" onclick={() => (asking = false)}>{tr("cancel")}</button>
      <button class="btn danger" onclick={reset}>{tr("resetYes")}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .card {
    gap: 2px;
  }
  .card-title {
    margin-bottom: 4px;
  }
  /* the on/off rows (Switch) breathe like the other rows */
  .card > :global(label.row) {
    padding: 8px 0;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 16px;
    padding: 10px 0;
  }
  .lbl {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1 1 200px;
    min-width: 0;
  }
  .lbl b {
    font-weight: 600;
  }
  .lbl small,
  .note {
    font-size: 12px;
    color: var(--muted);
    line-height: 1.4;
  }
  .lbl small.tone-ok {
    color: var(--ok-text);
  }
  .lbl small.tone-bad {
    color: var(--bad-text);
  }
  .pad {
    padding: 8px 0;
  }
  .path {
    overflow-wrap: anywhere;
    font-size: 11.5px;
  }
  .btns {
    display: flex;
    gap: 8px;
  }
</style>
