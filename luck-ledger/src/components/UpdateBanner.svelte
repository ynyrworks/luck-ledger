<script lang="ts">
  // 有新版本時的安靜提示：顯示版本與更新內容，使用者按「更新並重新啟動」才下載。
  import { api } from "../lib/api";
  import { app, installUpdate, skipUpdate, updateBlocker } from "../lib/state.svelte";

  let a = $derived(app.upd.available);
  let show = $derived(!!a && (!app.upd.later || app.upd.installing));
  let blocker = $derived(updateBlocker());
  let p = $derived(app.upd.progress);
  const mb = (n: number) => (n / 1048576).toFixed(1);
  let noteOpen = $state(false);
</script>

{#if show && a}
  <section class="upd card" aria-label="程式更新">
    <div class="top">
      <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true"><path d="M10 3v9m0 0 3.6-3.6M10 12 6.4 8.4M4 15.5h12" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" /></svg>
      <div class="tx">
        <b>有新版本 {a.version}</b><span class="small muted">目前 {a.current}・{a.mode === "installed" ? "安裝版" : "單一執行檔"}{a.pubDate ? `・${a.pubDate.slice(0, 10)}` : ""}</span>
      </div>
      {#if app.upd.installing}
        <span class="small muted stage" aria-live="polite">
          {#if p?.stage === "下載中" && p.total}下載中 {mb(p.done)} / {mb(p.total)} MB{:else if p?.stage === "重新啟動"}即將重新啟動…{:else}{p?.stage ?? "準備中"}…{/if}
        </span>
      {:else}
        <div class="acts">
          <button class="primary" onclick={installUpdate} disabled={!!blocker} title={blocker || "下載、驗證簽章、備份資料庫後重新啟動"}>更新並重新啟動</button>
          <button onclick={() => (app.upd.later = true)}>稍後</button>
          <button class="ghost" onclick={skipUpdate}>略過這一版</button>
        </div>
      {/if}
    </div>
    {#if app.upd.installing && p?.stage === "下載中" && p.total}
      <div class="prog" role="progressbar" aria-label="下載更新" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round((p.done / p.total) * 100)}><i style:width={`${Math.min(100, (p.done / p.total) * 100)}%`}></i></div>
    {/if}
    {#if blocker && !app.upd.installing}<p class="small muted">{blocker}。</p>{/if}
    {#if app.upd.error}
      <p class="small err" role="alert">{app.upd.error}</p>
      <div class="row"><button class="ghost" onclick={() => api.openExternal(app.upd.status?.releasesPage ?? "https://github.com/ynyrworks/luck-ledger/releases")}>開啟下載頁</button></div>
    {/if}
    {#if a.notes}
      <details bind:open={noteOpen}>
        <summary class="small">更新內容</summary>
        <div class="notes small">{a.notes}</div>
      </details>
    {/if}
    <p class="small faint">更新前會先備份資料庫；新版沒有正常開啟會自動回到目前版本。</p>
  </section>
{/if}

<style>
  .upd { margin-bottom: 14px; padding: 12px 14px; display: grid; gap: 6px; border-color: color-mix(in srgb, var(--accent) 45%, var(--line)); }
  .top { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .top > svg { color: var(--accent); flex: none; }
  .tx { display: grid; gap: 1px; flex: 1; min-width: 160px; }
  .acts { display: flex; gap: 6px; flex-wrap: wrap; }
  .stage { white-space: nowrap; }
  .prog { height: 6px; border-radius: 4px; background: var(--panel3); overflow: hidden; }
  .prog i { display: block; height: 100%; background: var(--accent); transition: width 0.2s; }
  .notes { white-space: pre-line; color: var(--text-dim); max-height: 180px; overflow: auto; padding: 6px 0 0; line-height: 1.6; overflow-wrap: anywhere; }
  .err { color: var(--danger); overflow-wrap: anywhere; }
  p { margin: 0; }
</style>
