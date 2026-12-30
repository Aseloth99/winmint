<script lang="ts">
  import { onMount } from "svelte";
  import "../app.css";
  import "../glass.css";
  import TitleBar from "#lib/TitleBar.svelte";
  import Banners from "#lib/Banners.svelte";
  import Side from "#lib/Side.svelte";
  import Home from "#lib/Home.svelte";
  import Backup from "#lib/Backup.svelte";
  import Restore from "#lib/Restore.svelte";
  import Clean from "#lib/Clean.svelte";
  import Usb from "#lib/Usb.svelte";
  import Care from "#lib/Care.svelte";
  import JobPage from "#lib/JobPage.svelte";
  import JobBar from "#lib/JobBar.svelte";
  import SettingsView from "#lib/SettingsView.svelte";
  import Panels from "#lib/Panels.svelte";
  import Welcome from "#lib/Welcome.svelte";
  import WindowToast from "#lib/WindowToast.svelte";
  import Tooltip from "#lib/Tooltip.svelte";
  import { store, PAGES, SECTIONS, type Page, type Panel, type Section } from "#lib/store.svelte.ts";
  import { update, type CheckResult } from "#lib/update.svelte.ts";
  import { tr } from "#lib/tr.ts";
  import { applyLook } from "#lib/prefs.ts";
  import { calm } from "#lib/calm.ts";
  import { mouseBack, noBrowserMenu } from "#lib/pagekeys.ts";

  onMount(() => {
    calm();
    noBrowserMenu();
    mouseBack();
    // Dev only (vite + mock, for screenshots): open a page / a dialog straight from the URL.
    if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
      const q = new URLSearchParams(window.location.search);
      const view = q.get("view") ?? "";
      if (view === "settings" || (PAGES as readonly string[]).includes(view)) setTimeout(() => store.go(view as Page), 150);
      const sec = q.get("section");
      if (sec && (SECTIONS as readonly string[]).includes(sec)) store.section = sec as Section;
      const check = q.get("check");
      if (check === "upToDate" || check === "failed" || check === "dev") update.check = check as CheckResult;
      const panel = q.get("panel");
      if (panel) setTimeout(() => (store.panel = { kind: panel } as Panel), 300);
    }
    void store.init();
    // The update on offer and how it is going; the tray's "Güncelle · vX" opens Settings > Updates.
    void update.start(() => {
      store.view = "settings";
      store.section = "update";
    });
  });

  $effect(() => {
    applyLook(document.documentElement, store.theme, store.design, store.accent);
    document.documentElement.lang = store.lang;
  });

  /** The window fills the height of the screen (maximised or snapped to a side): square corners, no shadow margin. */
  let docked = $state(false);
  function measure() {
    docked = window.innerHeight >= window.screen.availHeight - 2;
  }
  onMount(measure);

  const app = $derived(store.app);
  /** Something is asked or open over the window: the shortcuts rest. */
  const covered = $derived(!!store.panel || !store.settings?.welcomed);
  /** The page before the settings were opened. */
  let before: Page = "home";
  $effect(() => {
    if (store.view !== "settings") before = store.view;
  });
  const leave = () => store.go(before);
  /** A new page begins at its top. */
  let pages = $state<HTMLElement>();
  $effect(() => {
    void store.view;
    pages?.scrollTo(0, 0);
  });

  const DIGITS: readonly Page[] = ["home", "backup", "restore", "clean", "usb", "repair", "update", "security"];
  function keys(e: KeyboardEvent) {
    if (e.key === "Escape" && !covered) {
      if (store.view === "settings") leave();
      return;
    }
    if (!e.ctrlKey || e.altKey || !app) return;
    const k = e.key.toLowerCase();
    if (k === "q") {
      e.preventDefault();
      return void store.win("quit_app");
    }
    if (covered || document.querySelector("[role=dialog]")) return;
    if (k === ",") {
      e.preventDefault();
      return store.view === "settings" ? leave() : store.go("settings");
    }
    const page = DIGITS[Number(k) - 1];
    if (page) {
      e.preventDefault();
      store.go(page);
    }
  }
</script>

<svelte:window onresize={measure} onkeydown={keys} />

<div class={["shell", "main-window", { docked }]}>
  {#if store.view === "settings"}
    <TitleBar title={tr("settings")} onBack={leave} />
  {:else}
    <TitleBar />
  {/if}
  <main>
    {#if !app || !store.settings}
      <div class="loading"><span class="spin big"></span></div>
    {:else}
      <Banners />
      {#if store.view === "settings"}
        <SettingsView />
      {:else}
        <div class="body">
          <Side />
          <div class="pages" bind:this={pages}>
            {#if !store.pc || !store.backup || !store.clean}
              <div class="loading"><span class="spin big"></span><p class="muted">{tr("loading")}</p></div>
            {:else if store.view === "home"}
              <Home />
            {:else if store.view === "backup"}
              <Backup />
            {:else if store.view === "restore"}
              <Restore />
            {:else if store.view === "clean"}
              <Clean />
            {:else if store.view === "usb"}
              <Usb />
            {:else if store.view === "job"}
              <JobPage />
            {:else}
              {#key store.view}<Care page={store.view} />{/key}
            {/if}
          </div>
        </div>
        {#if store.job && store.view !== "job"}<JobBar />{/if}
      {/if}
    {/if}
  </main>
  {#if app && store.settings && !store.settings.welcomed}
    <Welcome />
  {:else}
    <Panels />
  {/if}
  <WindowToast />
</div>
<Tooltip />

<style>
  /* A transparent window: the page draws the rounded corners and the shadow itself (Windows 10 has neither for a
     frameless window). The margin is where the window is resized, like the invisible border of a normal window. */
  :global(html),
  :global(body) {
    background: transparent !important;
  }
  .shell {
    position: relative;
    margin: var(--win-margin);
    height: calc(100vh - 2 * var(--win-margin));
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg);
    border-radius: var(--win-radius);
    box-shadow:
      inset 0 0 0 1px color-mix(in srgb, var(--lo) 70%, transparent),
      var(--win-shadow);
  }
  main {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    container: main / inline-size;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 18px;
    padding: 6px 22px 18px;
  }
  .pages {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 18px;
    /* the soft shadows of the cards need room on every side of what scrolls */
    margin: -6px -16px -18px -14px;
    padding: 8px 16px 24px 14px;
    container: page / inline-size;
  }
  .pages > :global(*) {
    flex: none;
  }
  .loading {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    height: 60%;
  }
  .spin.big {
    width: 24px;
    height: 24px;
    border-width: 3px;
  }
</style>
