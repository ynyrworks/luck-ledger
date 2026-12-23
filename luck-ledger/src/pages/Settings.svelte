<script lang="ts">
  import { api } from "../lib/api";
  import { prefersReduced } from "../lib/motion";
  import { accountsOf, app, checkUpdate, gameView, go, saveSettings, shownGames } from "../lib/state.svelte";
  import type { ThemePref } from "../lib/types";
  import IconSettings from "../components/IconSettings.svelte";
  import MigrateCard from "../components/MigrateCard.svelte";

  const THEMES: [ThemePref, string, string][] = [["system", "跟隨系統", "跟著 Windows 的深淺色"], ["light", "淺色", "紙頁"], ["dark", "深色", "夜墨"]];
  const KEYS: [string, string][] = [
    ["Alt + 0", "總覽"],
    ["Alt + 1～9", "切換側欄上的遊戲（照側欄順序）"],
    ["Ctrl + 1～3", "切換分頁（統計、紀錄、更新與匯入）"],
    ["← →", "在分頁或卡池頁籤上切換"],
    ["F5", "更新紀錄（在總覽是全部更新）"],
    ["Ctrl + F", "搜尋紀錄"],
    ["Ctrl + E", "匯出目前帳號的 CSV"],
    ["Ctrl + ,", "設定"],
    ["Tab／Shift + Tab", "在按鈕與欄位間移動"],
    ["Esc", "關閉對話框或出金提示"],
  ];
  let reduced = $state(prefersReduced());
  // 可以自動更新的遊戲（白銀之城與只能匯入的除外），只列側欄上的
  let autoGames = $derived(shownGames().filter((g) => { const v = gameView(g); return v && v.auto !== "never"; }));
  const firstManual = (g: string) => gameView(g)?.auto === "afterFirstManual" && !accountsOf(g).some((a) => a.lastSync);
  function toggleGame(g: string, on: boolean) {
    const off = new Set(app.settings.autoSyncOff ?? []);
    if (on) off.delete(g);
    else off.add(g);
    saveSettings({ autoSyncOff: [...off] });
  }
  const when = (t: number) => (t ? new Date(t * 1000).toLocaleString("zh-TW", { hour12: false }) : "還沒有檢查過");
</script>

<header><h1>設定</h1></header>

<div class="stack">
  <section class="card" aria-label="外觀">
    <h2>外觀</h2>
    <div class="themes" role="radiogroup" aria-label="佈景">
      {#each THEMES as [id, label, hint] (id)}
        <label class={["theme", id, { on: app.settings.theme === id }]}>
          <input type="radio" name="theme" checked={app.settings.theme === id} onchange={() => saveSettings({ theme: id })} />
          <span class="swatch" aria-hidden="true"><i></i><i></i><i></i></span>
          <span><b>{label}</b><br /><span class="small muted">{hint}</span></span>
        </label>
      {/each}
    </div>
    <label class="opt"><input type="checkbox" checked={app.settings.animations} onchange={(e) => saveSettings({ animations: (e.target as HTMLInputElement).checked })} /> 動畫與過場效果（出金提示、數字與圖表進場、換頁）</label>
    {#if reduced}<p class="small muted ind">Windows 已開啟「減少動態效果」，所以目前不會播放動畫。</p>{/if}
    <label class="opt"><input type="checkbox" checked={app.settings.maskUid} onchange={(e) => saveSettings({ maskUid: (e.target as HTMLInputElement).checked })} /> 遮住 UID（截圖分享時比較安全）</label>
  </section>

  <IconSettings />

  <section class="card" aria-label="自動更新">
    <h2>自動更新</h2>
    <label class="opt"><input type="checkbox" checked={app.settings.autoSync} onchange={(e) => saveSettings({ autoSync: (e.target as HTMLInputElement).checked })} /> 開啟時自動更新紀錄</label>
    <div class="ind games" role="group" aria-label="開啟時自動更新的遊戲">
      {#each autoGames as g (g)}
        <label class="opt" title={firstManual(g) ? "自己按一次「更新紀錄」成功後才會加入自動更新" : ""}><input type="checkbox" disabled={!app.settings.autoSync} checked={!(app.settings.autoSyncOff ?? []).includes(g)} onchange={(e) => toggleGame(g, (e.target as HTMLInputElement).checked)} /> {gameView(g)?.short ?? g}{#if firstManual(g)}<span class="small faint">（自己更新過一次後才會開始）</span>{/if}</label>
      {/each}
    </div>
    <p class="small muted ind">只更新已加入、而且還能用的帳號；1 小時內更新過就略過，失敗不會一直重試。白銀之城一鍵讀取不會自動執行；0.3.0 新加入的遊戲要你自己成功更新過一次才會加入。開啟時會連線到這些遊戲的官方伺服器；官方不允許自動化工具，有帳號被處分的可能，不想承擔就關掉這個選項。側欄上的遊戲、順序與隱藏，到<button class="link" onclick={() => go("#/games")}>遊戲清單</button>調整。</p>
    <label class="opt"><input type="checkbox" checked={app.settings.autoUpdate} onchange={(e) => saveSettings({ autoUpdate: (e.target as HTMLInputElement).checked })} /> 自動檢查程式更新（一天最多一次）</label>
    <p class="small muted ind">目前版本 {app.upd.status?.current ?? app.info?.version}（{app.upd.status?.mode === "installed" ? "安裝版" : "單一執行檔"}）・上次檢查：{when(app.upd.status?.lastCheck ?? 0)}。只向 GitHub 讀取版本資訊，不送出任何紀錄或識別資料；有新版時會在畫面上方提示，按下「更新並重新啟動」才下載。</p>
    <div class="row ind">
      <button onclick={() => checkUpdate(true)} disabled={app.upd.checking || app.upd.status?.enabled === false}>{app.upd.checking ? "檢查中…" : "立即檢查"}</button>
      {#if app.upd.status?.enabled === false}<span class="small muted">測試模式不檢查更新</span>{:else if app.upd.checkMsg}<span class="small" aria-live="polite">{app.upd.checkMsg}</span>{/if}
    </div>
  </section>

  <section class="card" aria-label="資料">
    <h2>資料</h2>
    <p class="small muted">所有紀錄只存在這台電腦，不上傳到作者或任何第三方；沒有遙測。</p>
    <p class="small">資料夾：<code>{app.info?.dataDir}</code></p>
    <div class="row"><button onclick={() => api.openDataDir()}>開啟資料夾</button></div>
    <p class="small faint">備份：先關閉本程式，再把整個資料夾複製起來。</p>
  </section>

  <MigrateCard />

  <section class="card" aria-label="鍵盤快捷鍵">
    <h2>鍵盤快捷鍵</h2>
    <table class="keys">
      <tbody>{#each KEYS as [k, d] (k)}<tr><td><kbd>{k}</kbd></td><td>{d}</td></tr>{/each}</tbody>
    </table>
  </section>

  <section class="card" aria-label="關於">
    <h2>關於</h2>
    <p class="small">歐非手帳 LuckLedger {app.info?.version}・本機抽卡紀錄與運氣統計。評等依各遊戲官方公布的機率計算；玩家平均取自公開追蹤網站並註明來源。</p>
    <p class="small faint">遊戲名稱、角色名稱與圖片版權屬各遊戲公司；本程式是非官方工具，與各遊戲公司無關。本程式以 AGPL-3.0-only 授權，原始碼見 github.com/ynyrworks/luck-ledger；授權全文與第三方聲明（LICENSE、THIRD_PARTY.md）附在安裝版的安裝資料夾與原始碼裡。</p>
  </section>
</div>

<style>
  header { margin-bottom: 16px; }
  .opt { display: flex; gap: 8px; padding: 6px 0; }
  .ind { margin: -2px 0 4px 23px; }
  .games { display: flex; gap: 4px 18px; flex-wrap: wrap; }
  .row.ind { display: flex; gap: 10px; align-items: center; margin-top: 4px; }
  .themes { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 10px; margin-bottom: 8px; }
  .theme { display: flex; gap: 10px; align-items: center; padding: 10px 12px; border: 1px solid var(--line); border-radius: 10px; background: var(--panel2); cursor: pointer; }
  .theme.on { border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
  .theme input { position: absolute; opacity: 0; pointer-events: none; }
  .theme:has(input:focus-visible) { outline: 2px solid var(--focus); outline-offset: 2px; }
  .swatch { width: 46px; height: 32px; border-radius: 7px; border: 1px solid var(--line-strong); display: grid; grid-template-columns: 12px 1fr; grid-template-rows: 1fr 1fr; gap: 3px; padding: 4px; flex: none; }
  .swatch i { border-radius: 2px; }
  .swatch i:first-child { grid-row: 1 / 3; }
  .theme.dark .swatch { background: #0f1115; } .theme.dark .swatch i { background: #282d38; } .theme.dark .swatch i:last-child { background: #f2ad3d; }
  .theme.light .swatch { background: #f3efe6; } .theme.light .swatch i { background: #ddd5c5; } .theme.light .swatch i:last-child { background: #b47800; }
  .theme.system .swatch { background: linear-gradient(115deg, #f3efe6 50%, #0f1115 50%); } .theme.system .swatch i { background: #8a8f9b; } .theme.system .swatch i:last-child { background: #e0a22e; }
  .keys td { border: 0; padding: 4px 12px 4px 0; }
  .keys td:first-child { white-space: nowrap; }
</style>
