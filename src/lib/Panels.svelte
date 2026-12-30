<script lang="ts">
  /** The questions over the window: stopping a job, and quitting while one runs. */
  import Dialog from "./Dialog.svelte";
  import { store } from "./store.svelte";
  import { tr } from "./tr";

  const close = () => (store.panel = null);
  const erases = $derived(store.job?.job === "deploy" || store.job?.job === "usb");
  function stop() {
    close();
    void store.cmd("stop_job");
  }
</script>

{#if store.panel?.kind === "stop"}
  <Dialog title={tr("jobStopAsk")} icon="stop" onClose={close}>
    <p>{tr(erases ? "jobStopErase" : "jobStopText")}</p>
    {#snippet actions()}
      <button class="btn" onclick={close}>{tr("jobGoOn")}</button>
      <button class="btn danger" onclick={stop}>{tr("jobStop")}</button>
    {/snippet}
  </Dialog>
{:else if store.panel?.kind === "quit"}
  <Dialog title={tr("quitTitle")} icon="power" onClose={close}>
    <p>{tr("quitText")}</p>
    {#if erases}<p class="tone-bad">{tr("jobStopErase")}</p>{/if}
    {#snippet actions()}
      <button class="btn" onclick={close}>{tr("cancel")}</button>
      <button class="btn danger" onclick={() => store.cmd("quit_anyway")}>{tr("quitGo")}</button>
    {/snippet}
  </Dialog>
{/if}
