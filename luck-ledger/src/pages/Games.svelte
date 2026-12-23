<script lang="ts">
  // 遊戲清單：側欄要顯示哪些遊戲、順序，以及還沒加入的遊戲。
  // 偵測只查這台電腦的安裝位置，不連線、不讀帳號或紀錄。
  import { accountsOf, addGame, app, gameView, go, hideGame, howToGet, moveGame, refreshGames } from "../lib/state.svelte";

  let detecting = $state(false);
  let shown = $derived(app.games?.visible ?? []);
  let others = $derived((app.games?.order ?? []).filter((g) => !shown.includes(g)));
  const HOW: Record<string, string> = { installed: "Windows 安裝清單", steam: "Steam 遊戲庫", epic: "Epic 遊戲庫", locallow: "遊戲資料夾" };
  const detected = (g: string) => app.games?.detected[g];
  const hasRecords = (g: string) => !!app.games?.withRecords.includes(g);

  async function redetect() {
    detecting = true;
    await refreshGames(true);
    detecting = false;
  }
  async function add(g: string) {
    await addGame(g);
    go(`#/g/${g}/data`);
  }
  /** 沒有加入的遊戲與原因（盤點日期 2026-12-23） */
  const NOT: [string, string][] = [
    ["崩壞3rd", "官方沒有可在電腦上讀取的網頁抽卡紀錄。"],
    ["戰雙帕彌什", "官方沒有可在電腦上讀取的網頁抽卡紀錄。"],
    ["重返未來：1999", "現有工具都要攔截遊戲連線（代理伺服器），本程式不這樣做。"],
    ["少女前線 2：追放", "現有工具要從記錄檔取出帳號登入憑證或攔截連線，本程式不這樣做。"],
    ["藍色星原：旅謠", "目前只有截圖辨識或解開遊戲通訊的做法。"],
    ["明日方舟國際服／台服", "只有貼瀏覽器 Cookie 的單一來源，無法交叉核對，先不加入。"],
  ];
</script>

<header class="ph">
  <h1>遊戲清單</h1>
  <p class="muted small">側欄與總覽只顯示有紀錄、在這台電腦找到，或你自己加入的遊戲。隱藏不會刪除紀錄。</p>
</header>

<div class="stack">
  <section class="card" aria-label="側欄上的遊戲">
    <h2>側欄上的遊戲</h2>
    {#if !shown.length}
      <p class="muted small">還沒有。從下面挑一款加入。</p>
    {:else}
      <ul class="list">
        {#each shown as g, i (g)}
          {const gv = $derived(gameView(g))}
          {const n = $derived(accountsOf(g).length)}
          <li style:--gc={`var(--g-${g})`}>
            <span class="dot" aria-hidden="true">{gv?.short.slice(0, 1)}</span>
            <div class="info">
              <a href={`#/g/${g}/stats`}><b>{gv?.name ?? g}</b></a>
              <span class="small muted">{howToGet(g)}{#if n}・{n} 個帳號{:else if detected(g)}・在這台電腦找到{/if}</span>
            </div>
            <div class="acts">
              <button class="ghost small" onclick={() => moveGame(g, -1)} disabled={i === 0} aria-label={`${gv?.short}往上移`} title="往上移">↑</button>
              <button class="ghost small" onclick={() => moveGame(g, 1)} disabled={i === shown.length - 1} aria-label={`${gv?.short}往下移`} title="往下移">↓</button>
              <button class="ghost small" onclick={() => hideGame(g)} title={hasRecords(g) ? "從側欄與總覽拿掉；紀錄保留，之後可以再加回來" : "從側欄拿掉"}>隱藏</button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section class="card" aria-label="加入遊戲">
    <div class="row between">
      <h2>加入遊戲</h2>
      <button class="ghost small" onclick={redetect} disabled={detecting}>{detecting ? "偵測中…" : "重新偵測"}</button>
    </div>
    {#if !others.length}
      <p class="muted small">支援的遊戲都已經在側欄上了。</p>
    {:else}
      <ul class="list">
        {#each others as g (g)}
          {const gv = $derived(gameView(g))}
          {const d = $derived(detected(g))}
          <li style:--gc={`var(--g-${g})`}>
            <span class="dot" aria-hidden="true">{gv?.short.slice(0, 1)}</span>
            <div class="info">
              <b>{gv?.name ?? g}</b>{#if d}<span class="tag">在這台電腦找到（{HOW[d.how] ?? d.how}）</span>{/if}{#if hasRecords(g)}<span class="tag">有紀錄・已隱藏</span>{/if}
              <span class="small muted">{howToGet(g)}{#if gv?.retention}・官方保留{gv.retention}{/if}</span>
            </div>
            <div class="acts"><button onclick={() => add(g)}>加入</button></div>
          </li>
        {/each}
      </ul>
    {/if}
    <p class="small faint">偵測只查這台電腦的安裝位置（Windows 安裝清單、Steam 與 Epic 的遊戲庫、遊戲在 AppData 留下的資料夾名稱），不連線，也不讀帳號或紀錄。</p>
  </section>

  <section class="card" aria-label="沒有加入的遊戲">
    <h2>沒有加入的遊戲</h2>
    <p class="small muted">本程式不讀遊戲記憶體、不攔截連線、不繞過驗證；只能這樣取得紀錄的遊戲先不加入。</p>
    <table class="not">
      <tbody>{#each NOT as [n, why] (n)}<tr><td>{n}</td><td class="small muted">{why}</td></tr>{/each}</tbody>
    </table>
  </section>
</div>

<style>
  .ph { margin-bottom: 16px; }
  .ph p { margin: 4px 0 0; }
  .list { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
  .list li { display: flex; align-items: center; gap: 12px; padding: 8px 6px; border-radius: 9px; }
  .list li:hover { background: var(--panel2); }
  .dot { width: 28px; height: 28px; border-radius: 8px; display: grid; place-items: center; font-weight: 700; font-size: 13px; flex: none;
    color: var(--gc); background: color-mix(in srgb, var(--gc) 16%, transparent); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--gc) 45%, transparent); }
  .info { flex: 1; display: grid; gap: 2px; min-width: 0; }
  .info a { color: var(--text); text-decoration: none; }
  .info a:hover { text-decoration: underline; }
  .info .tag { margin-left: 8px; }
  .acts { display: flex; gap: 4px; flex: none; }
  .acts .small { padding: 2px 9px; }
  .not td { border: 0; padding: 4px 14px 4px 0; vertical-align: top; }
  .not td:first-child { white-space: nowrap; }
</style>
