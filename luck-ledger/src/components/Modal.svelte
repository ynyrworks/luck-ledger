<script lang="ts">
  import type { Snippet } from "svelte";
  let { title, open = $bindable(false), children, actions }: { title: string; open?: boolean; children: Snippet; actions?: Snippet } = $props();
  let dlg: HTMLDialogElement | undefined = $state();
  $effect(() => {
    if (!dlg) return;
    if (open && !dlg.open) dlg.showModal();
    if (!open && dlg.open) dlg.close();
  });
</script>

<dialog bind:this={dlg} onclose={() => (open = false)} aria-label={title}>
  <h2>{title}</h2>
  <div class="body">{@render children()}</div>
  <div class="row act">
    <button onclick={() => (open = false)}>取消</button>
    {#if actions}{@render actions()}{/if}
  </div>
</dialog>

<style>
  dialog { background: var(--panel); color: var(--text); border: 1px solid var(--line-strong); border-radius: 14px; padding: 18px 20px; width: min(520px, 90vw); box-shadow: var(--shadow); }
  dialog[open] { animation: pop var(--t-mid) var(--ease) both; }
  dialog::backdrop { background: var(--scrim); }
  .body { margin: 12px 0 16px; }
  .act { justify-content: flex-end; }
  @keyframes pop { from { opacity: 0; transform: translateY(8px) scale(.98); } }
</style>
