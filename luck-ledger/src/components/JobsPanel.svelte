<script lang="ts">
  // 右下角的工作面板：進行中的工作有進度與取消；沒完成的工作留著，說明原因與下一步。
  import { api } from "../lib/api";
  import { nextStep } from "../lib/advice";
  import { app, cancelUpdate } from "../lib/state.svelte";
  // 開啟時的自動更新在總覽上顯示進度，這裡不重複
  let autoIds = $derived(new Set(app.update.auto ? app.update.items.map((i) => i.jobId).filter(Boolean) : []));
  let visible = $derived(app.jobs.filter((j) => j.kind !== "icons-auto" && !autoIds.has(j.id) && (j.running || j.error || j.warnings.length)).slice(-3));
  const pct = (d: number, t: number) => (t > 0 ? Math.min(100, Math.round((d / t) * 100)) : 0);
  async function dismiss(id: number) {
    await api.jobDismiss(id).catch(() => {});
    app.jobs = app.jobs.filter((x) => x.id !== id);
  }
  let queue = $derived(app.update.running && !app.update.auto ? app.update.items.filter((i) => i.status !== "skip") : []);
</script>

{#if visible.length}
  <section class="jobs" aria-label="背景工作">
    {#if queue.length > 1}
      <div class="qh small">
        <span>全部更新：第 {queue.filter((i) => i.status !== "wait").length} / {queue.length} 款{app.update.cancelling ? "（取消中…）" : ""}</span>
        <button class="ghost" onclick={cancelUpdate} disabled={app.update.cancelling}>全部取消</button>
      </div>
    {/if}
    {#each visible as j (j.id)}
      <div class={["job", { fail: !!j.error && !j.cancelled, warn: !j.error && !j.running && j.warnings.length > 0 }]}>
        <div class="hd">
          <b>{j.title}</b>
          {#if j.running}
            <button class="ghost" onclick={() => api.jobCancel(j.id)} title="取消（已完成的部分會保留）">取消</button>
          {:else}
            <button class="ghost" onclick={() => dismiss(j.id)} aria-label={`關閉「${j.title}」`}>✕</button>
          {/if}
        </div>
        {#if j.running}
          <div class="small muted" aria-live="off">{j.stage}{j.total ? `・${j.done} / ${j.total}` : ""}{j.added ? `・新增 ${j.added}` : ""}</div>
          <div class={["prog", { indet: !j.total }]} role="progressbar" aria-label={j.title} aria-valuemin="0" aria-valuemax="100" aria-valuenow={j.total ? pct(j.done, j.total) : undefined}><i style:width={j.total ? `${pct(j.done, j.total)}%` : undefined}></i></div>
        {:else if j.error}
          <div class="small">{j.cancelled ? "已取消" : j.error}{j.added ? `（已先寫入 ${j.added} 筆）` : ""}</div>
          <div class="small muted">{nextStep(j.cancelled ? "已取消" : j.error, { kind: j.kind, game: j.game })}</div>
        {:else}
          <div class="small muted">完成，但有 {j.warnings.length} 則提醒：</div>
        {/if}
        {#if j.warnings.length}
          <ul class="small warns">{#each j.warnings as w, i (i)}<li>{w}</li>{/each}</ul>
        {/if}
      </div>
    {/each}
  </section>
{/if}

<style>
  .jobs { position: fixed; right: 18px; bottom: 16px; display: grid; gap: 8px; z-index: 40; width: min(400px, 60vw); }
  .qh { display: flex; align-items: center; justify-content: space-between; background: var(--panel3); border-radius: 8px; padding: 4px 6px 4px 12px; color: var(--text-dim); }
  .job { background: var(--panel); border: 1px solid var(--line-strong); border-radius: 12px; padding: 10px 12px; box-shadow: var(--shadow); display: grid; gap: 5px; animation: jin var(--t-mid) var(--ease) both; }
  .job.fail { border-color: color-mix(in srgb, var(--danger-fill) 60%, var(--line)); }
  .job.warn { border-color: color-mix(in srgb, var(--warn) 55%, var(--line)); }
  .hd { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .hd button, .qh button { padding: 2px 8px; font-size: 12px; }
  .warns { margin: 0; padding-left: 18px; color: var(--text-dim); display: grid; gap: 2px; }
  .small { overflow-wrap: anywhere; line-height: 1.5; }
  @keyframes jin { from { opacity: 0; transform: translateY(10px); } }
</style>
