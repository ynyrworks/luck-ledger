<script lang="ts">
  // 角色與武器圖片（設定頁）：預設在背景自動下載，這裡可以關掉、立即更新、清除，並看占用空間與各款狀態。
  // 抓的一律是整份公開圖鑑（不是只抓你有的角色），請求不帶 UID、token 或紀錄。
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { isOffline, nextStep } from "../lib/advice";
  import { app, accountsOf, autoIcons, GAME_IDS, gameView, iconGameOf, loadAllIcons, shownGames, onJobDone, refreshIconInfo, runningJob, saveSettings, toast } from "../lib/state.svelte";
  import type { IconGameResult } from "../lib/types";
  import Modal from "./Modal.svelte";

  let manual = $derived(runningJob("icons"));
  let auto = $derived(runningJob("icons-auto"));
  let job = $derived(manual ?? auto);
  let results = $state<IconGameResult[] | null>(null);
  let error = $state("");
  let busy = $state(false);
  let clearOpen = $state(false);
  let info = $derived(app.iconInfo);
  let available = $derived(GAME_IDS.filter((g) => app.icons[g]?.available));
  let cachedTotal = $derived(available.reduce((a, g) => a + (app.icons[g]?.cached ?? 0), 0));
  let pct = $derived(job?.total ? Math.min(100, Math.round((job.done / job.total) * 100)) : 0);
  const short = (g: string) => gameView(g)?.short ?? g;
  const size = (b: number) => (b >= 1 << 20 ? (b / (1 << 20)).toFixed(1) + " MB" : b > 0 ? Math.max(1, Math.round(b / 1024)) + " KB" : "0");
  const hasRecords = (g: string) => accountsOf(g).some((a) => a.pullCount > 0);
  /** 幾秒後 → 白話 */
  const soon = (s: number) => (s < 90 ? "約 1 分鐘後" : s < 3600 ? `約 ${Math.round(s / 60)} 分鐘後` : s < 86400 ? `約 ${Math.round(s / 3600)} 小時後` : "明天");

  async function updateNow() {
    error = "";
    results = null;
    try {
      await api.iconsDownload([...available]);
    } catch (e) {
      error = (e as Error).message;
    }
  }

  async function pickFolder() {
    const p = await api.pickFile("folder").catch(() => null);
    if (!p) return;
    busy = true;
    error = "";
    try {
      const r = await api.iconsImport(p);
      await loadAllIcons(true);
      await refreshIconInfo();
      toast(`已匯入 ${r.total} 張圖片`, "ok");
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = false;
    }
  }

  async function clear() {
    clearOpen = false;
    try {
      const r = await api.iconsClear();
      results = null;
      error = "";
      await loadAllIcons(true);
      await refreshIconInfo();
      toast(`已清除 ${r.removed} 個檔案`, "ok", app.settings.autoIcons ? "自動下載開著，之後需要時會再抓回來。" : "之後要圖片時按「立即更新」。");
    } catch (e) {
      toast("沒有清除", "err", (e as Error).message);
    }
  }

  async function setAuto(on: boolean) {
    await saveSettings({ autoIcons: on });
    if (on) autoIcons();
  }

  onMount(() => {
    refreshIconInfo();
    return onJobDone((j) => {
      if (j.kind !== "icons") return;
      error = j.cancelled ? "" : j.error;
      results = ((j.result as { games?: IconGameResult[] } | null)?.games ?? null) as IconGameResult[] | null;
    });
  });
</script>

<section class="card setup" aria-label="角色與武器圖片">
  <div class="row between">
    <h2>角色與武器圖片</h2>
    <span class="small muted" role="status">{info ? `${info.files ? `${cachedTotal} 張・占用 ${size(info.bytes)}` : "還沒有圖片"}` : ""}</span>
  </div>

  <label class="opt"><input type="checkbox" checked={app.settings.autoIcons} onchange={(e) => setAuto((e.target as HTMLInputElement).checked)} /> 自動下載圖片</label>
  <p class="small muted ind">
    有紀錄的遊戲會在背景自己抓好，不用等也不擋操作；之後每天最多檢查一次有沒有新角色。抓的是整份公開圖鑑（不是只抓你有的角色），請求不帶 UID、token 或紀錄。{app.settings.autoIcons ? "" : "目前已關閉，要圖片時按「立即更新」。"}
  </p>

  <ul class="games">
    {#each shownGames() as g (g)}
      {const shared = $derived(iconGameOf(g) !== g)}
      {const st = $derived(app.icons[iconGameOf(g)])}
      {const a = $derived(info?.games[g])}
      {const res = $derived(results?.find((r) => r.game === g))}
      <li style:--gc={`var(--g-${g})`}>
        <i class="dot" aria-hidden="true"></i>
        <span class="nm">{short(g)}</span>
        {#if shared}
          <span class="small muted">和{short(iconGameOf(g))}共用同一份圖鑑</span>
        {:else if !st?.available}
          <span class="small muted">沒有公開圖片來源</span>
        {:else}
          <span class="small">{#if st.cached}<span class="ok">✓</span> {st.cached} 張{st.total > st.cached ? `（圖鑑共 ${st.total}）` : ""}{:else}<span class="muted">{hasRecords(g) ? "還沒有" : "沒有紀錄，有了才會抓"}</span>{/if}</span>
          {#if (res?.error || (a && a.failures > 0 && a.lastError)) && st.total > 0 && st.cached >= st.total}
            <!-- 圖片都在，只是最近一次檢查有沒有新角色時沒連上 -->
            <span class="small muted">上次檢查新角色時沒連上{#if app.settings.autoIcons && info?.retryIn}，{soon(info.retryIn)}會自己再試{/if}</span>
          {:else if res?.error || (a && a.failures > 0 && a.lastError)}
            <span class="small warn-t">上次沒抓完：{res?.error || a?.lastError}{#if app.settings.autoIcons && info?.retryIn}，{soon(info.retryIn)}會自己再試{/if}</span>
          {:else if st.cached && st.updatedAt}
            <span class="small faint">更新於 {st.updatedAt}</span>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>

  {#if job}
    <div class="run" aria-live="polite">
      <div class="small muted">{auto && !manual ? "背景下載中：" : ""}{job.stage}{job.total ? `・${job.done} / ${job.total}` : ""}</div>
      <div class={["prog", { indet: !job.total }]} role="progressbar" aria-label="下載圖片" aria-valuemin="0" aria-valuemax="100" aria-valuenow={job.total ? pct : undefined}><i style:width={job.total ? `${pct}%` : undefined}></i></div>
    </div>
  {/if}
  {#if error}
    <div class="note danger" role="alert"><b>{isOffline(error) ? "目前連不上網路" : "沒有完成"}</b>：{error}。{nextStep(error, { kind: "icons" })}</div>
  {/if}

  <div class="row">
    {#if job}
      <button onclick={() => api.jobCancel(job.id)}>取消下載</button>
    {:else}
      <button class={{ primary: !app.settings.autoIcons }} onclick={updateNow} disabled={busy}>立即更新</button>
      <button onclick={pickFolder} disabled={busy}>從資料夾匯入…</button>
      <button class="ghost" onclick={() => (clearOpen = true)} disabled={busy || !info?.files}>清除快取</button>
    {/if}
  </div>
  <details class="small">
    <summary>圖片從哪裡來？</summary>
    <ul class="src">
      {#each GAME_IDS as g (g)}
        {const st = $derived(app.icons[g])}
        {#if st?.available}<li>{short(g)}：<button class="link" onclick={() => api.openExternal(st.home).catch(() => {})}>{st.source}</button>{st.note ? `（${st.note}）` : ""}</li>{/if}
      {/each}
    </ul>
    <p class="faint">只連這些公開來源。抓不到的物品會先用名稱首字代替。圖片的著作權屬於各遊戲公司，只存在你的電腦，不會隨程式散布。</p>
  </details>
</section>

<Modal title="清除圖片快取" bind:open={clearOpen}>
  <p>要刪掉已下載的 {info?.files ?? 0} 個圖片檔（{size(info?.bytes ?? 0)}）嗎？</p>
  <p class="small muted">抽卡紀錄與統計不受影響。{app.settings.autoIcons ? "自動下載開著，之後需要時會再抓回來；不想要圖片的話，先把「自動下載圖片」關掉。" : ""}</p>
  {#snippet actions()}<button class="primary danger-bg" onclick={clear}>清除</button>{/snippet}
</Modal>

<style>
  .setup { display: grid; gap: 10px; }
  .opt { display: flex; gap: 8px; font-weight: 600; }
  .ind { margin: -6px 0 0 23px; }
  .games { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
  .games li { display: flex; align-items: center; gap: 12px; min-height: 32px; padding: 3px 10px; background: var(--panel2); border-radius: 8px; flex-wrap: wrap; }
  .dot { width: 9px; height: 9px; border-radius: 3px; background: var(--gc); flex: none; }
  .nm { font-weight: 600; min-width: 5em; }
  .run { display: grid; gap: 5px; }
  .src { margin: 6px 0; padding-left: 18px; display: grid; gap: 3px; color: var(--text-dim); }
</style>
