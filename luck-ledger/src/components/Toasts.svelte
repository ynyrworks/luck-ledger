<script lang="ts">
  import { app, dismissToast } from "../lib/state.svelte";
</script>

<div class="toasts" role="status" aria-live="polite">
  {#each app.toasts as t (t.id)}
    <div class="toast {t.kind}">
      <div class="tx"><b>{t.text}</b>{#if t.hint}<span>{t.hint}</span>{/if}</div>
      <button class="ghost x" onclick={() => dismissToast(t.id)} aria-label="關閉提示">✕</button>
    </div>
  {/each}
</div>

<style>
  .toasts { position: fixed; right: 18px; top: 16px; display: grid; gap: 8px; z-index: 55; width: min(400px, 60vw); }
  .toast { display: flex; gap: 8px; align-items: flex-start; background: var(--panel); border: 1px solid var(--line); border-left: 4px solid var(--accent); padding: 10px 8px 10px 14px; border-radius: 10px;
    box-shadow: var(--shadow); animation: tin var(--t-mid) var(--ease) both; font-size: 13px; }
  .toast.ok { border-left-color: var(--ok-fill); } .toast.err { border-left-color: var(--danger-fill); }
  .tx { display: grid; gap: 3px; flex: 1; min-width: 0; }
  .tx b { font-weight: 600; }
  .tx span { color: var(--text-dim); font-size: 12.5px; white-space: pre-line; line-height: 1.55; overflow-wrap: anywhere; }
  .x { padding: 0 6px; font-size: 12px; color: var(--text-dim); }
  @keyframes tin { from { opacity: 0; transform: translateX(14px); } }
</style>
