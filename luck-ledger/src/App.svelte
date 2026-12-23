<script lang="ts">
  import { onMount, tick } from "svelte";
  import { api } from "./lib/api";
  import { app, applySettings, autoIcons, autoSyncOnLaunch, initJobs, initUpdater, loadAllIcons, parseHash, refreshAccounts, refreshGames, refreshOverview, toast } from "./lib/state.svelte";
  import UpdateBanner from "./components/UpdateBanner.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import JobsPanel from "./components/JobsPanel.svelte";
  import Toasts from "./components/Toasts.svelte";
  import GoldReveal from "./components/GoldReveal.svelte";
  import Overview from "./pages/Overview.svelte";
  import Game from "./pages/Game.svelte";
  import SettingsPage from "./pages/Settings.svelte";
  import GamesPage from "./pages/Games.svelte";
  import { keys } from "./lib/keys";
  import { runShots } from "./lib/shots";

  let booted = $state(false);
  let main: HTMLElement | undefined = $state();
  const frame = () => new Promise((r) => requestAnimationFrame(() => r(null)));

  async function boot() {
    app.fatal = "";
    try {
      app.info = await api.appInfo();
      app.settings = app.info.settings;
      applySettings();
      // 遊戲清單先讀（要在任何設定寫入前判斷是不是從舊版升級）
      await refreshGames();
      await Promise.all([refreshAccounts(), initJobs(), loadAllIcons(), refreshOverview(), api.iconsSources().then((s) => (app.iconSources = s), () => {})]);
      // 圖片在背景自動補，不擋畫面；沒抓到的先用名稱首字
      autoIcons();
    } catch (e) {
      app.fatal = (e as Error).message;
    }
    booted = true;
  }

  onMount(() => {
    const onHash = () => {
      app.route = parseHash(location.hash);
      // 換頁後回到頂端，並把鍵盤焦點移到內容區，方便接著用 Tab 操作
      if (main) {
        main.scrollTop = 0;
        main.focus({ preventScroll: true });
      }
    };
    window.addEventListener("hashchange", onHash);
    const clock = setInterval(() => (app.now = Date.now()), 60_000);
    (async () => {
      await boot();
      await tick();
      await frame();
      await api.appReady().catch(() => {});
      if (!app.fatal) {
        // 畫面先出來，再在背景更新紀錄與檢查程式更新
        autoSyncOnLaunch();
        initUpdater();
      }
      if (app.info?.testMode) runShots().catch((e) => toast("截圖失敗", "err", (e as Error).message));
    })();
    return () => {
      window.removeEventListener("hashchange", onHash);
      clearInterval(clock);
    };
  });
  let pageKey = $derived(app.route.page === "game" ? `g:${app.route.game}` : app.route.page);
</script>

<svelte:window onkeydown={keys} oncontextmenu={(e) => {
  const t = e.target as HTMLElement;
  if (!t.closest("input, textarea")) e.preventDefault();
}} />

<a class="skip" href="#main" onclick={(e) => { e.preventDefault(); main?.focus(); }}>跳到主要內容</a>
<div class="shell">
  <Sidebar />
  <main id="main" tabindex="-1" bind:this={main}>
    {#if app.fatal}
      <div class="card empty" role="alert">
        <h2>資料讀不出來</h2>
        <p class="muted">{app.fatal}</p>
        <p class="small muted">你的紀錄還在電腦裡，沒有被改動。先再試一次；還是不行的話，關掉程式重開。</p>
        <div class="row acts"><button class="primary" onclick={boot}>再試一次</button></div>
      </div>
    {:else if !booted}
      <div class="boot"><div class="skeleton" style="height:120px"></div><div class="skeleton" style="height:260px"></div></div>
    {:else}
      <UpdateBanner />
      {#key pageKey}
        <div class="pagein">
          {#if app.route.page === "game"}
            <Game game={app.route.game} tab={app.route.tab} />
          {:else if app.route.page === "settings"}
            <SettingsPage />
          {:else if app.route.page === "games"}
            <GamesPage />
          {:else}
            <Overview />
          {/if}
        </div>
      {/key}
    {/if}
  </main>
  <GoldReveal />
  <Toasts />
  <JobsPanel />
</div>

<style>
  .shell { display: grid; grid-template-columns: auto 1fr; height: 100vh; }
  main { overflow: auto; padding: 20px 26px 40px; outline: none; scroll-behavior: smooth; }
  :global([data-motion="off"]) main { scroll-behavior: auto; }
  .boot { display: grid; gap: 14px; }
  .skip { position: fixed; left: 12px; top: -60px; z-index: 100; background: var(--accent); color: var(--accent-ink); padding: 8px 14px; border-radius: 8px; font-weight: 600; text-decoration: none; }
  .skip:focus { top: 10px; }
</style>
