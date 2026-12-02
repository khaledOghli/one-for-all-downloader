<script lang="ts">
  import { bridge } from "./bridge";
  import { app } from "./state.svelte";
  import type { Job } from "./types";

  let dialog = $state<HTMLDialogElement>();
  let job = $state<Job | null>(null);

  const remove = (j: Job, files: boolean) => app.attempt(() => bridge.remove(j.id, files));
  /** Files go where they can be taken back from. */
  const bin = /Windows/.test(navigator.userAgent) ? "Recycle Bin" : "Trash";

  /** Asks only when something would be lost. */
  export function ask(j: Job) {
    if (j.state === "queued" || j.state === "scheduled" || j.state === "failed") return void remove(j, false);
    job = j;
    dialog?.showModal();
  }

  function closed() {
    const answer = dialog?.returnValue;
    if (dialog) dialog.returnValue = "";
    if (job && (answer === "list" || answer === "files")) void remove(job, answer === "files");
  }
</script>

<dialog bind:this={dialog} closedby="any" aria-labelledby="remove-title" onclose={closed}>
  <h1 id="remove-title" style="font-size: 1.25rem">{job?.state === "done" ? "Remove this download?" : "Stop this download?"}</h1>
  <p class="cut" title={job?.title}>{job?.title}</p>
  <form method="dialog" class="row wrap" style="justify-content: flex-end">
    {#if job?.state === "done" && !app.info?.hosted}
      <button class="btn danger" value="files">Move the file to the {bin}</button>
      <button class="btn" value="list">Remove from list</button>
    {:else}
      <button class="btn danger" value="list">{job?.state === "done" ? "Remove it" : "Stop and discard"}</button>
    {/if}
    <!-- svelte-ignore a11y_autofocus -->
    <button class="btn" value="" autofocus>Keep</button>
  </form>
</dialog>
