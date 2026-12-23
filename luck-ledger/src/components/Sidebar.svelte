<script lang="ts">
  import { freshness } from "../lib/advice";
  import { app, accountsOf, gameView, runningJob, saveSettings, shownGames, staleAware } from "../lib/state.svelte";
  import type { ThemePref } from "../lib/types";
  let w = $state(0);
  let narrow = $derived(w > 0 && w < 1180);
  let auto = $derived(runningJob("icons-auto"));
  let autoPct = $derived(auto?.total ? Math.min(100, Math.round((auto.done / auto.total) * 100)) : 0);
  const isOn = (page: string, game = "") => app.route.page === page && (!game || app.route.game === game);
  const THEMES: [ThemePref, string][] = [["system", "跟隨系統"], ["light", "淺色"], ["dark", "深色"]];
  let themeLabel = $derived(THEMES.find(([k]) => k === app.settings.theme)?.[1] ?? "跟隨系統");
  function cycleTheme() {
    const i = THEMES.findIndex(([k]) => k === app.settings.theme);
    saveSettings({ theme: THEMES[(i + 1) % THEMES.length][0] });
  }
  /** 這款遊戲的狀態：更新中、該更新了、或沒事 */
  function status(id: string): "run" | "stale" | "" {
    if (app.jobs.some((j) => j.running && j.game === id)) return "run";
    const accs = app.overview?.find((g) => g.game === id)?.accounts ?? [];
    return accs.length && accs.every((a) => staleAware(id, freshness(a.account.lastSync, a.latestMs, app.now)).level === "stale") ? "stale" : "";
  }
</script>

<svelte:window bind:innerWidth={w} />

<nav class={["side", { narrow }]} aria-label="主選單">
  <div class="brand" title="歐非手帳 LuckLedger">
    <!-- 程式圖示（中尺寸版，原稿在 assets/icon/b-sparkle-mid.svg） -->
    <svg viewBox="0 0 256 256" width="28" height="28" aria-hidden="true">
      <rect x="10" y="10" width="236" height="236" rx="54" fill="#26304a" stroke="#4d5d88" stroke-width="6"/>
      <path d="M128 216C104 202 76 198 34 203V112C76 106 104 110 128 126C152 110 180 106 222 112V203C180 198 152 202 128 216Z" fill="#d3c9b3"/>
      <path d="M128 204C104 190 78 186 42 191V104C78 98 104 102 128 118Z" fill="#f3eee2"/>
      <path d="M128 204C152 190 178 186 214 191V104C178 98 152 102 128 118Z" fill="#f3eee2"/>
      <path d="M128 14 Q136.4 61.6 184 70 Q136.4 78.4 128 126 Q119.6 78.4 72 70 Q119.6 61.6 128 14Z" fill="#f2ad3d"/>
    </svg>
    {#if !narrow}<span>歐非手帳</span>{/if}
  </div>
  <a href="#/" class={{ on: isOn("overview") }} aria-current={isOn("overview") ? "page" : undefined} title="總覽（Alt+0）">
    <span class="ic" aria-hidden="true">
      <svg viewBox="0 0 20 20" width="18" height="18"><rect x="2.5" y="2.5" width="6.2" height="6.2" rx="1.6" /><rect x="11.3" y="2.5" width="6.2" height="6.2" rx="1.6" /><rect x="2.5" y="11.3" width="6.2" height="6.2" rx="1.6" /><rect x="11.3" y="11.3" width="6.2" height="6.2" rx="1.6" /></svg>
    </span>{#if !narrow}<span class="lbl">總覽</span>{/if}
  </a>
  <div class="sep">{#if !narrow}遊戲{/if}</div>
  {#each shownGames() as id, i (id)}
    {const g = $derived(gameView(id))}
    {const n = $derived(accountsOf(id).length)}
    {const st = $derived(status(id))}
    <a href={`#/g/${id}/${app.route.page === "game" ? app.route.tab : "stats"}`} class={{ on: isOn("game", id) }} aria-current={isOn("game", id) ? "page" : undefined}
      title={`${g?.name ?? id}${i < 9 ? `（Alt+${i + 1}）` : ""}${st === "stale" ? "・超過一週沒更新" : st === "run" ? "・更新中" : ""}`} style:--gc={`var(--g-${id})`}>
      <span class="dot" aria-hidden="true">{g?.short.slice(0, 1)}{#if st}<i class="st {st}"></i>{/if}</span>
      {#if !narrow}
        <span class="lbl">{g?.short ?? id}</span>
        {#if st === "stale"}<span class="hint">該更新了</span>{:else if st === "run"}<span class="hint run">更新中</span>{:else if n > 1}<span class="cnt">{n} 個帳號</span>{/if}
      {/if}
    </a>
  {/each}
  <a href="#/games" class={["add", { on: isOn("games") }]} aria-current={isOn("games") ? "page" : undefined} title="加入遊戲、隱藏與排序">
    <span class="ic" aria-hidden="true"><svg viewBox="0 0 20 20" width="18" height="18"><path d="M10 4.5v11M4.5 10h11" stroke-linecap="round" /></svg></span>{#if !narrow}<span class="lbl">加入遊戲</span>{/if}
  </a>
  <div class="fill"></div>
  {#if auto}
    <div class="amb" role="status" title={`正在背景補上角色圖片，不影響操作${auto.stage ? `（${auto.stage}）` : ""}`}>
      {#if !narrow}<span class="small">補上圖片中{auto.total ? ` ${autoPct}%` : "…"}</span>{/if}
      <div class={["prog", { indet: !auto.total }]}><i style:width={auto.total ? `${autoPct}%` : undefined}></i></div>
    </div>
  {/if}
  <button class="item ghost" onclick={cycleTheme} title={`佈景：${themeLabel}（點一下切換）`} aria-label={`佈景：${themeLabel}，點一下切換`}>
    <span class="ic" aria-hidden="true">
      <svg viewBox="0 0 20 20" width="18" height="18"><circle cx="10" cy="10" r="6.5" /><path d="M10 3.5a6.5 6.5 0 0 0 0 13z" class="half" /></svg>
    </span>{#if !narrow}<span class="lbl">{themeLabel}</span>{/if}
  </button>
  <a href="#/settings" class={{ on: isOn("settings") }} aria-current={isOn("settings") ? "page" : undefined} title="設定（Ctrl+,）">
    <span class="ic" aria-hidden="true">
      <svg viewBox="0 0 20 20" width="18" height="18"><path d="M3 5.5h8M15 5.5h2M3 10h2M9 10h8M3 14.5h9M16 14.5h1" stroke-linecap="round" /><circle cx="13" cy="5.5" r="1.9" /><circle cx="7" cy="10" r="1.9" /><circle cx="14" cy="14.5" r="1.9" /></svg>
    </span>{#if !narrow}<span class="lbl">設定</span>{/if}
  </a>
</nav>

<style>
  .side { width: 196px; background: var(--panel); border-right: 1px solid var(--line); display: flex; flex-direction: column; padding: 14px 10px; gap: 2px; }
  .side.narrow { width: 64px; align-items: center; }
  .brand { display: flex; align-items: center; gap: 10px; font-weight: 700; font-size: 16px; padding: 2px 8px 14px; letter-spacing: 1px; }
  a, .item { display: flex; align-items: center; gap: 10px; padding: 8px 10px; border-radius: 9px; color: var(--text-dim); text-decoration: none; width: 100%; border: 0; font: inherit; text-align: left; }
  .narrow a, .narrow .item { justify-content: center; padding: 8px 0; }
  a:hover, .item:hover:not(:disabled) { background: var(--panel2); color: var(--text); }
  a.on { background: var(--panel3); color: var(--text); font-weight: 600; }
  .ic { width: 24px; height: 24px; display: grid; place-items: center; flex: none; }
  .ic svg { fill: none; stroke: currentColor; stroke-width: 1.6; }
  .ic .half { fill: currentColor; stroke: none; }
  .dot { position: relative; width: 24px; height: 24px; border-radius: 7px; display: grid; place-items: center; font-size: 12px; font-weight: 700; flex: none;
    color: var(--gc); background: color-mix(in srgb, var(--gc) 16%, transparent); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--gc) 45%, transparent); }
  a.on .dot { background: var(--gc); color: var(--panel); }
  .st { position: absolute; right: -3px; top: -3px; width: 9px; height: 9px; border-radius: 50%; border: 2px solid var(--panel); }
  .st.stale { background: var(--warn); } .st.run { background: var(--accent); animation: pulse 1.1s ease-in-out infinite; }
  .lbl { flex: 1; white-space: nowrap; }
  .cnt, .hint { font-size: 11px; color: var(--text-faint); white-space: nowrap; }
  .hint { color: var(--warn); } .hint.run { color: var(--accent); }
  .sep { font-size: 11px; color: var(--text-faint); padding: 14px 10px 4px; min-height: 18px; }
  .fill { flex: 1; }
  a.add { color: var(--text-faint); }
  a.add.on { color: var(--text); }
  .amb { display: grid; gap: 5px; padding: 6px 10px 10px; color: var(--text-dim); width: 100%; }
  .amb .prog { height: 4px; }
  @keyframes pulse { 50% { opacity: .35; } }
</style>
