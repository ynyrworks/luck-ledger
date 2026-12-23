<script lang="ts">
  // 更新與匯入：每款遊戲最常用的動作（更新／一鍵讀取）放最上面；
  // 手動貼上、舊資料匯入等進階方式收在「其他方式」裡。
  import { onDestroy, onMount } from "svelte";
  import { api } from "../lib/api";
  import { nextStep } from "../lib/advice";
  import { app, bumpData, gameView, go, iconGameOf, onJobDone, refreshAccounts, runningJob, selectAccount, startUpdate, toast } from "../lib/state.svelte";
  import { fmtInt, fmtTs, maskUid, serverLabel } from "../lib/format";
  import type { Account, ImportResult, YostarStatus } from "../lib/types";
  import Modal from "../components/Modal.svelte";
  import MigrateCard from "../components/MigrateCard.svelte";

  let { game, account }: { game: string; account: Account | undefined } = $props();
  let gv = $derived(gameView(game));
  let accs = $derived(app.accounts.filter((a) => a.game === game));
  let icon = $derived(app.icons[iconGameOf(game)]);
  let syncing = $derived(!!runningJob("sync", game, account?.id));
  const fail = (title: string, e: unknown, kind = "sync") => {
    const m = (e as Error).message;
    toast(title, "err", `${m}\n${nextStep(m, { kind, game })}`);
  };

  // ── 帳號 ──
  let showIds = $state(false);
  let renaming = $state<Account | null>(null);
  let renameText = $state("");
  let renameOpen = $state(false);
  let deleting = $state<Account | null>(null);
  let deleteOpen = $state(false);

  async function doRename() {
    if (!renaming) return;
    try {
      await api.setNickname(renaming.id, renameText);
      renameOpen = false;
      await bumpData();
    } catch (e) {
      toast("名稱沒有改成", "err", (e as Error).message);
    }
  }
  async function doDelete() {
    if (!deleting) return;
    try {
      await api.deleteAccount(deleting.id);
      deleteOpen = false;
      toast("已刪除帳號與它的紀錄", "ok");
      await bumpData();
    } catch (e) {
      toast("沒有刪除", "err", (e as Error).message);
    }
  }
  async function forget(a: Account) {
    try {
      await api.forgetToken(a.id);
      await refreshAccounts();
      toast("已刪除保存的登入", "ok", "紀錄還在；之後要更新時再重新加入帳號。");
    } catch (e) {
      toast("沒有刪除", "err", (e as Error).message);
    }
  }

  // ── 終末地 ──
  let provider = $state("gryphline");
  let accToken = $state("");
  let manServer = $state("2");
  let manToken = $state("");
  const LOGIN = { gryphline: "https://user.gryphline.com/", hypergryph: "https://user.hypergryph.com/" } as Record<string, string>;
  const TOKEN = { gryphline: "https://web-api.gryphline.com/cookie_store/account_token", hypergryph: "https://web-api.hypergryph.com/account/info/hg" } as Record<string, string>;
  let hasLogin = $derived(game === "endfield" || game === "arknights" || game === "arknights_yostar");
  let loginProvider = $derived(game === "arknights" ? "hypergryph" : provider);
  let needLogin = $derived(hasLogin && (!account || !account.hasToken));
  async function login() {
    try {
      if (game === "arknights") await api.arknightsLogin(accToken);
      else await api.endfieldLogin(provider, accToken);
      accToken = "";
    } catch (e) {
      fail("沒辦法加入帳號", e, "login");
    }
  }
  async function manual() {
    try {
      await api.endfieldManual(manServer === "1" ? "hypergryph" : "gryphline", manServer, manToken);
      manToken = "";
    } catch (e) {
      fail("沒辦法開始更新", e, "manual");
    }
  }
  async function legacy() {
    if (!account) return;
    const p = await api.pickFile("tauri").catch(() => null);
    if (!p) return;
    try {
      const r = await api.importTauriLegacy(account.id, p);
      toast("舊版資料匯入完成", "ok", r.added ? `新增 ${fmtInt(r.added)} 筆` : "這些紀錄之前都匯入過了");
      await bumpData();
    } catch (e) {
      fail("舊版資料沒有匯入", e, "import");
    }
  }

  // ── 明日方舟日／英／韓服：程式開的 Yostar 帳號中心視窗 ──
  let ysServer = $state("jp");
  let ysStatus = $state<YostarStatus | null>(null);
  let ysTimer: ReturnType<typeof setInterval> | undefined;
  /** 這次開啟視窗後是否已經自動讀過一次（失敗不自動重試，避免一直打帳號中心） */
  let ysTried = false;
  let ysBusy = $derived(!!runningJob("login", game));
  async function ysOpen() {
    try {
      await api.yostarOpen(ysServer);
      ysTried = false;
      ysPoll();
    } catch (e) {
      fail("沒辦法開啟登入視窗", e, "login");
    }
  }
  /** 只問本機視窗停在哪個網址（不連線）；停到帳號中心的 /user 就自動讀一次。 */
  function ysPoll() {
    clearInterval(ysTimer);
    ysTimer = setInterval(async () => {
      try {
        const s = await api.yostarStatus();
        ysStatus = s;
        if (!s.open) return clearInterval(ysTimer);
        if (s.loggedIn && !ysTried && !ysBusy) {
          ysTried = true;
          await ysRead();
        }
      } catch {
        clearInterval(ysTimer);
      }
    }, 1500);
  }
  async function ysRead() {
    try {
      await api.yostarRead();
    } catch (e) {
      fail("還不能讀取紀錄", e, "login");
    }
  }
  async function ysClear() {
    try {
      toast(await api.yostarClear(), "ok");
      ysStatus = null;
      await refreshAccounts();
    } catch (e) {
      fail("沒有清除", e, "login");
    }
  }
  onDestroy(() => clearInterval(ysTimer));

  // ── 原神、絕區零、星穹鐵道、鳴潮：讀遊戲快取或記錄檔 ──
  let dataFolder = $state("");
  let hoyoDefault = $state<string | null>(null);
  let detectedPath = $derived(app.games?.detected[game]?.path ?? "");
  let newBusy = $derived(!!runningJob("sync", game, 0));
  /** 有帳號：照常更新（有填資料夾或網址就帶上）；沒有帳號：第一次更新，依官方回傳的 UID 建立帳號。 */
  async function hoyoSync() {
    const input = dataFolder.trim();
    try {
      if (account) {
        if (!input) return startUpdate(account);
        await api.startSync(account.id, "", input);
      } else {
        await api.startNewSync(game, input || (game === "wuwa" ? detectedPath : ""));
      }
    } catch (e) {
      fail("沒辦法開始更新", e);
    }
  }
  async function pickFolder() {
    const p = await api.pickFile("folder").catch(() => null);
    if (p) dataFolder = p;
  }
  const RECORD_PAGE: Record<string, string> = { hsr: "躍遷畫面裡的紀錄", zzz: "調頻畫面裡的紀錄", genshin: "祈願畫面裡的「歷史記錄」", wuwa: "喚取畫面裡的「喚取紀錄」" };
  const FOLDER_EG: Record<string, string> = {
    hsr: "例如 D:\\Star Rail\\Game\\StarRail_Data",
    zzz: "例如 D:\\ZenlessZoneZero Game\\ZenlessZoneZero_Data",
    genshin: "例如 D:\\Genshin Impact\\Genshin Impact Game\\GenshinImpact_Data",
    wuwa: "例如 D:\\Wuthering Waves，或貼上 https://aki-gm-resources… 開頭的紀錄網址",
  };

  // ── 本程式匯出的 CSV（備份還原、換電腦） ──
  async function importCsv() {
    if (!account) return;
    const p = await api.pickFile("csv").catch(() => null);
    if (!p) return;
    try {
      const r = await api.importCsv(account.id, p);
      toast("CSV 匯入完成", "ok", summary(r));
      await bumpData();
    } catch (e) {
      fail("CSV 沒有匯入", e, "import");
    }
  }
  async function importFile(kind: "uigf" | "hoyo" | "nte" | "apurl", useDefault = false) {
    const p: string | null = useDefault ? hoyoDefault : await api.pickFile(kind).catch(() => null);
    if (!p) return;
    try {
      await api.importFile(kind, p);
    } catch (e) {
      fail("沒辦法開始匯入", e, "import");
    }
  }

  // ── 白銀之城 ──
  let silverPool = $state("");
  let silverPaste = $state("");
  let silverUid = $state("");
  let silverManualPool = $state("limited");
  let silverText = $state("");
  let pages = $state<string[]>([""]);
  let silverMsg = $state("");
  let silverErr = $state(false);
  let silverDetails = $state<string[]>([]);
  let silverBusy = $derived(!!runningJob("silver", "silverpalace"));
  async function silverRead(input: string) {
    silverPaste = "";
    if (!input.trim()) return;
    silverDetails = [];
    try {
      await api.silverDirect(input, silverPool);
    } catch (e) {
      fail("沒辦法開始讀取", e, "silver");
    }
  }
  /** 一鍵讀取：只有使用者自己按這顆按鈕才會執行，不會自動或定時執行。 */
  async function oneclick() {
    silverDetails = [];
    try {
      await api.silverOneclick(silverPool);
    } catch (e) {
      fail("沒辦法開始讀取", e, "silver");
    }
  }
  function summary(r: ImportResult) {
    const a = Object.values(r.added).reduce((x, y) => x + y, 0);
    const s = Object.values(r.skipped).reduce((x, y) => x + y, 0);
    return `新增 ${a} 筆${s ? `，略過 ${s} 筆重複` : ""}`;
  }
  async function silverImport(usePages: boolean) {
    silverMsg = "";
    silverErr = false;
    try {
      let parsed: unknown[] | null = null;
      if (usePages) {
        parsed = pages.map((t, i) => {
          try {
            const v = JSON.parse(t);
            return { ...v, number: i + 1 };
          } catch {
            throw new Error(`第 ${i + 1} 頁不是有效的 JSON`);
          }
        });
      }
      const r = await api.importSilver(silverUid, silverManualPool, usePages ? "" : silverText, parsed);
      silverMsg = summary(r);
      toast("白銀之城匯入完成", "ok", silverMsg);
      if (!usePages) silverText = "";
      else pages = [""];
      await bumpData();
    } catch (e) {
      silverMsg = (e as Error).message;
      silverErr = true;
    }
  }
  async function loadTextFile() {
    const p = await api.pickFile("text").catch(() => null);
    if (p) silverText = await api.readTextFile(p).catch((e) => (toast("檔案讀不了", "err", e.message), silverText));
  }

  onMount(() => {
    if (gv?.imports.includes("hoyo")) api.defaultHoyoPath().then((p) => (hoyoDefault = p)).catch(() => {});
    return onJobDone((j) => {
      if (j.kind === "silver" && j.result && typeof j.result === "object") silverDetails = ((j.result as { details?: string[] }).details ?? []);
      if ((j.kind === "login" || j.kind === "manual" || j.kind === "sync") && !j.error && j.game === game) {
        const id = (j.result as { accountId?: number })?.accountId;
        if (id) selectAccount(game, id);
      }
    });
  });
  const who = (a: Account) => a.nickname || maskUid(a.roleId || a.uid, app.settings.maskUid);
</script>

<div class="stack">
  <!-- ───── 最常用的動作 ───── -->
  {#if game === "endfield"}
    <section class="card main" aria-label="更新紀錄">
      {#if !needLogin && account}
        <div class="hero">
          <div>
            <h2>更新紀錄</h2>
            <p class="muted">按一下就會向官方讀取新的抽卡紀錄，只會新增，不會改動已有的資料。</p>
            <p class="small muted">{who(account)}・{serverLabel(account)}・{account.lastSync ? `上次更新 ${fmtTs(account.lastSync)}` : "還沒更新過"}</p>
          </div>
          <button class="primary big" onclick={() => startUpdate(account)} disabled={syncing}>{syncing ? "更新中…" : "更新紀錄"}</button>
        </div>
      {:else}
        <h2>{account ? "重新登入後才能更新" : "加入帳號"}</h2>
        <p class="muted">{account ? "這個帳號沒有保存登入。照下面三步再做一次，之後就能一鍵更新。" : "做一次就好，之後只要按「更新紀錄」。"}</p>
        {@render loginSteps()}
      {/if}
    </section>
  {:else if gv?.sync === "hoyoCache" || gv?.sync === "wuwaLog"}
    <section class="card main" aria-label="更新紀錄">
      <div class="hero">
        <div>
          <h2>{account ? "更新紀錄" : "第一次更新"}</h2>
          <ol class="plain">
            <li>先在遊戲裡開一次抽卡紀錄頁（{RECORD_PAGE[game] ?? "抽卡紀錄"}）。</li>
            <li>回來按「{account ? "更新紀錄" : "讀取紀錄"}」。只會新增，不會改動已有的資料。{#if !account}讀到後會依官方回傳的 UID 建立帳號。{/if}</li>
          </ol>
          {#if account}
            <p class="small muted">{who(account)}・{account.lastSync ? `上次更新 ${fmtTs(account.lastSync)}` : "還沒更新過"}</p>
          {:else if detectedPath}
            <p class="small muted">在這台電腦找到遊戲：<code>{detectedPath}</code></p>
          {/if}
        </div>
        <button class="primary big" onclick={hoyoSync} disabled={syncing || newBusy}>{syncing || newBusy ? "讀取中…" : account ? "更新紀錄" : "讀取紀錄"}</button>
      </div>
      <details class="fold" open={!account && game === "wuwa" && !detectedPath}>
        <summary>{game === "wuwa" ? "找不到遊戲？指定遊戲資料夾或貼上紀錄網址" : "找不到遊戲？指定遊戲資料夾"}</summary>
        <p class="small muted">平常不用填，程式會自己找。找不到時，把遊戲的資料夾{game === "wuwa" ? "（或紀錄網址）" : ""}填在這裡再按上面的按鈕。</p>
        <div class="row">
          <input class="grow" bind:value={dataFolder} placeholder={FOLDER_EG[game] ?? ""} aria-label="遊戲資料夾" spellcheck="false" />
          <button onclick={pickFolder}>選擇資料夾…</button>
        </div>
      </details>
      {#if game === "wuwa"}
        <div class="note small">
          <p><b>怎麼取得：</b>程式讀遊戲記錄檔（Client.log）裡的喚取紀錄網址，就是遊戲內紀錄頁用的那一個，再向官方紀錄伺服器（gmserver-api.aki-game2.com／.net）讀取。網址大約 1 小時內有效，程式不保存。記錄檔如果是加密格式就讀不到，請改用貼上網址。</p>
          <p><b>帳號風險：</b>只讀取官方紀錄頁本來就會讀的資料，不改動遊戲、不讀記憶體；但這不是官方提供的功能，官方仍可能限制。</p>
        </div>
      {/if}
      {#if gv?.retention}<p class="small faint">官方只保留{gv.retention}的紀錄，記得定期更新。</p>{/if}
    </section>
  {:else if game === "arknights"}
    <section class="card main" aria-label="更新紀錄">
      {#if !needLogin && account}
        <div class="hero">
          <div>
            <h2>更新紀錄</h2>
            <p class="muted">按一下就會向官網讀取新的尋訪紀錄，只會新增，不會改動已有的資料。</p>
            <p class="small muted">{who(account)}・{account.lastSync ? `上次更新 ${fmtTs(account.lastSync)}` : "還沒更新過"}</p>
          </div>
          <button class="primary big" onclick={() => startUpdate(account)} disabled={syncing}>{syncing ? "更新中…" : "更新紀錄"}</button>
        </div>
      {:else}
        <h2>{account ? "重新登入後才能更新" : "加入帳號"}</h2>
        <p class="muted">目前只支援國服（官服）。做一次就好，之後只要按「更新紀錄」。</p>
        {@render loginSteps()}
      {/if}
      {#if gv?.retention}<p class="small faint">官方只保留{gv.retention}的紀錄，記得定期更新。</p>{/if}
    </section>
  {:else if game === "arknights_yostar"}
    <section class="card main" aria-label="更新紀錄">
      {#if !needLogin && account}
        <div class="hero">
          <div>
            <h2>更新紀錄</h2>
            <p class="muted">按一下就會向 Yostar 帳號中心讀取尋訪紀錄，只會新增，不會改動已有的資料。</p>
            <p class="small muted">{who(account)}・{account.lastSync ? `上次更新 ${fmtTs(account.lastSync)}` : "還沒更新過"}</p>
          </div>
          <button class="primary big" onclick={() => startUpdate(account)} disabled={syncing}>{syncing ? "更新中…" : "更新紀錄"}</button>
        </div>
      {:else}
        <h2>{account ? "重新登入後才能更新" : "加入帳號"}</h2>
        <p class="muted">在程式開的 Yostar 帳號中心視窗自己登入一次，之後只要按「更新紀錄」。日服、國際服（英文）、韓服都可以，各自分開記。</p>
        {@render yostarSteps()}
      {/if}
      {#if gv?.retention}<p class="small faint">官方只保留{gv.retention}的紀錄，記得定期更新。</p>{/if}
    </section>
  {:else if gv?.sync === "importOnly"}
    <section class="card main" aria-label="匯入紀錄">
      <div class="hero">
        <div>
          <h2>匯入紀錄檔</h2>
          {#if game === "nte"}
            <p class="muted">用 NTE Gacha Exporter 匯出的 JSON（history.json）匯入，重複的自動略過。</p>
            <p class="small muted">異環沒有可以從本機讀取的紀錄網址，現有工具都要擷取遊戲封包；本程式不擷取封包，所以只做匯入。匯出檔沒有 UID，紀錄會放在同一個「匯入」帳號。</p>
          {:else if game === "promilia"}
            <p class="muted">用 AP-Url 的紀錄檔匯入：AP-Url 帳號資料夾裡的 records.json（AP-Url「設定 → 導入導出 → JSON 導出定位」會打開這個資料夾），或它的 JSON 匯入格式。重複的自動略過。</p>
            <p class="small muted">藍色星原沒有可以從本機讀取的紀錄網址。AP-Url 是用截圖文字辨識（OCR）讀遊戲內「歷史記錄」頁的工具；本程式只讀它存下的檔案，不做 OCR、不讀記憶體、不攔截連線。AP-Url 標示星級待確認的紀錄不會匯入（會告訴你幾筆），在 AP-Url 核對好再匯入一次就會補上，已匯入的不會重複。</p>
          {/if}
        </div>
        <button class="primary big" onclick={() => importFile(game === "promilia" ? "apurl" : "nte")}>選擇檔案…</button>
      </div>
      {#if game === "promilia"}
        <div class="note small">
          <p><b>風險：</b>AP-Url 的自動模式會模擬點擊遊戲畫面幫你翻頁；手動模式由你自己翻頁，比較保守。用哪一種、承擔多少風險由你自己判斷。<button class="link" onclick={() => api.openExternal("https://github.com/33kurumi/AP-Url").catch(() => {})}>AP-Url（GitHub）</button></p>
        </div>
        <p class="small faint">官方公告只寫弦定觀測 90 抽內必得限定五星（第 71 抽起機率遞增），沒有公布基礎機率，所以只顯示弦定觀測的保底計數，不給運氣評價；其他卡池只顯示次數。</p>
      {:else}
        <p class="small faint">這款遊戲沒有公開的機率與保底資料可以核對，只顯示次數，不給運氣評價。</p>
      {/if}
    </section>
  {:else if game === "silverpalace"}
    <section class="card main" aria-label="讀取官方紀錄">
      <div class="hero">
        <div>
          <h2>讀取官方紀錄</h2>
          <p class="muted">先在這台電腦登入遊戲，再按「一鍵讀取」。只有你按下時才會執行，程式不會自動或定時讀取。</p>
        </div>
        <div class="row">
          <select bind:value={silverPool} aria-label="要讀取的卡池">
            <option value="">全部卡池</option>
            {#each gv?.categories ?? [] as c (c.nativeType)}<option value={c.nativeType}>{c.name}</option>{/each}
          </select>
          <button class="primary big" onclick={oneclick} disabled={silverBusy}>{silverBusy ? "讀取中…" : "一鍵讀取"}</button>
        </div>
      </div>
      <div class="note">
        <p><b>帳號風險：</b>這不是官方提供的功能。官方禁止使用自動化工具，使用一鍵讀取有帳號被處分的可能；能接受這個風險再使用，不想承擔就改用下方的匯入檔案。</p>
        <p><b>連線：</b>程式在你的電腦上執行，沒有作者的伺服器。一鍵讀取用本機的登入授權連線遊戲官方伺服器（login.elementagames.com、pd-release-…-gacha.silverpalacegame.com）取回紀錄；授權字串只放在記憶體、用完清除，不寫檔，紀錄與登入資料不會傳給作者或第三方。讀取時每頁間隔 0.6 秒、卡池間隔 1.5 秒，遇到官方限流（HTTP 429）會自動放慢重試，請不要連續重按。</p>
        <p class="small muted">做法參考 SilverPalaceTools（silverpalacetools.com）的 import-tracker.beta1.ps1（AGPL-3.0-only，2026-12-22 讀取），本程式以 Rust 重寫，與該站沒有隸屬關係。</p>
      </div>
      {#if silverDetails.length}
        <div class="details small" role="status">{#each silverDetails as d, i (i)}<div>{d}</div>{/each}</div>
      {/if}
    </section>
  {/if}

  <!-- ───── 已有的帳號 ───── -->
  <section class="card" aria-label="已加入的帳號">
    <div class="row between">
      <h2>帳號</h2>
      {#if accs.length}<label class="small"><input type="checkbox" bind:checked={showIds} /> 顯示完整 ID</label>{/if}
    </div>
    {#if !accs.length}
      <p class="muted small">還沒有{gv?.short}帳號。{game === "silverpalace" ? "讀取或匯入後會自動建立。" : hasLogin ? "照上面的步驟加入。" : gv?.sync === "importOnly" ? "匯入紀錄後會自動建立。" : "第一次讀取或匯入紀錄後會自動建立。"}</p>
    {:else}
      <table>
        <thead><tr><th>名稱</th><th>ID</th><th>伺服器</th><th>筆數</th><th>上次更新</th>{#if hasLogin}<th>保存的登入</th>{/if}<th><span class="sr">操作</span></th></tr></thead>
        <tbody>
          {#each accs as a (a.id)}
            <tr class={{ cur: a.id === account?.id }}>
              <td>{a.nickname || "—"}{#if a.id === account?.id && accs.length > 1}<span class="tag">目前</span>{/if}</td>
              <td class="num">{maskUid(a.roleId || a.uid, app.settings.maskUid && !showIds)}</td>
              <td>{serverLabel(a)}</td>
              <td class="num">{fmtInt(a.pullCount)}</td>
              <td class="small">{a.lastSync ? fmtTs(a.lastSync) : "—"}</td>
              {#if hasLogin}<td class="small">{a.hasToken ? "有" : "沒有"}</td>{/if}
              <td class="acts">
                {#if a.id !== account?.id}<button class="ghost small" onclick={() => selectAccount(game, a.id)}>切換</button>{/if}
                <button class="ghost small" onclick={() => { renaming = a; renameText = a.nickname; renameOpen = true; }}>改名</button>
                {#if a.hasToken}<button class="ghost small" onclick={() => forget(a)} title="刪除保存在這台電腦的登入，紀錄保留">忘記登入</button>{/if}
                <button class="ghost small danger" onclick={() => { deleting = a; deleteOpen = true; }}>刪除</button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>

  <!-- ───── 其他方式（收合） ───── -->
  <section class="card others" aria-label="其他方式">
    <h2>其他方式</h2>
    <p class="small muted">上面的方法行不通，或手上有別的紀錄檔時才需要。</p>

    {#if game === "endfield"}
      {#if !needLogin}
        <details class="fold">
          <summary>加入另一個帳號，或重新登入</summary>
          {@render loginSteps()}
        </details>
      {/if}
      <details class="fold">
        <summary>手動貼上抽卡憑證（u8 token）更新一次</summary>
        <p class="small muted">如果你用別的方法拿到抽卡網址裡的 <code>u8_token</code>，可以貼在這裡更新一次。它很快就會過期，程式不會保存。</p>
        <div class="row">
          <label>伺服器 <select bind:value={manServer}><option value="2">亞服</option><option value="3">歐美服</option><option value="1">國服</option></select></label>
          <input class="grow" type="password" bind:value={manToken} placeholder="u8 token" aria-label="u8 token" autocomplete="off" spellcheck="false" />
          <button onclick={manual} disabled={!manToken.trim() || !!runningJob("manual")}>更新一次</button>
        </div>
      </details>
      <details class="fold">
        <summary>匯入更早的桌面版資料（endfield_gacha.db）</summary>
        <p class="small muted">遊戲只保留約半年的紀錄，更早的資料值得留著。會匯入到目前選的帳號，重複的自動略過。</p>
        <button onclick={legacy} disabled={!account}>選擇舊資料庫…</button>
        {#if !account}<span class="small muted">要先有帳號。</span>{/if}
      </details>
      <details class="fold">
        <summary>搬入舊版程式（單檔版）的紀錄</summary>
        <MigrateCard compact />
      </details>
    {:else if game === "arknights"}
      {#if !needLogin}
        <details class="fold">
          <summary>加入另一個帳號，或重新登入</summary>
          {@render loginSteps()}
        </details>
      {/if}
    {:else if game === "arknights_yostar"}
      {#if !needLogin}
        <details class="fold">
          <summary>加入另一服的帳號，或重新登入</summary>
          {@render yostarSteps()}
        </details>
      {/if}
    {:else if gv?.imports.includes("hoyo")}
      <details class="fold" open={!account}>
        <summary>匯入紀錄檔（HoYo.Gacha、UIGF）</summary>
        {@render hoyoImport(false)}
      </details>
      {#if game === "zzz" || game === "hsr"}
        <details class="fold">
          <summary>搬入舊版程式（單檔版）的紀錄</summary>
          <MigrateCard compact />
        </details>
      {/if}
    {:else if game === "silverpalace"}
      <details class="fold">
        <summary>手動貼上入口字串</summary>
        <p class="small muted">一鍵讀取不能用時，可以把自己的完整入口字串貼進來，貼上就會開始讀取。同樣有限速，字串不會保存。請不要貼帳號密碼或網址，用完記得清除剪貼簿歷程。</p>
        <input class="wide" type="password" autocomplete="off" spellcheck="false" placeholder="貼上完整入口字串" aria-label="貼上完整入口字串" bind:value={silverPaste}
          onpaste={(e) => { const t = e.clipboardData?.getData("text") ?? ""; e.preventDefault(); silverRead(t); }}
          onkeydown={(e) => { if (e.key === "Enter") silverRead(silverPaste); }} disabled={silverBusy} />
      </details>
      <details class="fold">
        <summary>匯入備份，或自己填</summary>
        <div class="row">
          <input bind:value={silverUid} placeholder="UID 或自己取的代號" aria-label="UID 或自己取的代號" />
          <select bind:value={silverManualPool} aria-label="匯入到哪個卡池">
            {#each gv?.categories ?? [] as c (c.nativeType)}<option value={c.nativeType}>{c.name}</option>{/each}
          </select>
        </div>
        <p class="small muted">可以直接貼 Silver Palace Pity 的 Export JSON（會自動分到各卡池）。自己填的話一行一抽：「序號,星級,名稱,時間」，從最舊的第 1 抽開始編號，時間可省略；限時池的當期限定五星填 5UP、非限定填 5歪、不確定填 5。</p>
        <textarea bind:value={silverText} rows="5" aria-label="破幕紀錄" placeholder={"1,3,物品名稱\n2,5UP,角色名稱,2026-12-14 12:00:00"}></textarea>
        <div class="row">
          <button class="primary" onclick={() => silverImport(false)} disabled={!silverText.trim()}>匯入</button>
          <button onclick={loadTextFile}>從檔案載入…</button>
        </div>
        <details>
          <summary>匯入官方逐頁回應</summary>
          <p class="small muted">每格貼一頁 get_list 的成功回應本文，最新為第 1 頁；須同一帳號、同一卡池且包含全部頁數。請勿貼請求、網址或憑證。</p>
          {#each pages as _, i (i)}
            <textarea bind:value={pages[i]} rows="3" aria-label={`第 ${i + 1} 頁`} placeholder={`第 ${i + 1} 頁回應`}></textarea>
          {/each}
          <div class="row">
            <button onclick={() => (pages = [...pages, ""])}>增加一頁</button>
            <button class="primary" onclick={() => silverImport(true)} disabled={!pages.some((p) => p.trim())}>檢查並匯入全部頁面</button>
            <button class="ghost" onclick={() => (pages = [""])}>清空</button>
          </div>
        </details>
        {#if silverMsg}<p class={["small", silverErr ? "err" : "ok"]} role="status">{silverErr ? `沒有匯入：${silverMsg}。請對照上面的格式修正後再試。` : silverMsg}</p>{/if}
      </details>
      <details class="fold">
        <summary>搬入舊版程式（單檔版）的紀錄</summary>
        <MigrateCard compact />
      </details>
    {/if}
    {#if gv?.imports.includes("csv")}
      <details class="fold">
        <summary>匯回本程式匯出的 CSV（備份還原、換電腦）</summary>
        <p class="small muted">選 0.3.0 以後在「匯出 CSV」存下的檔案，會匯入到目前選的帳號，重複的自動略過。</p>
        <button onclick={importCsv} disabled={!account}>選擇 CSV…</button>
        {#if !account}<span class="small muted">要先有帳號。</span>{/if}
      </details>
    {/if}
  </section>

  <p class="small muted foot">
    角色與武器圖片：{icon?.available ? (icon.cached ? `已有 ${icon.cached} 張` : "還沒有") : "這款遊戲沒有公開來源"}。
    <button class="link" onclick={() => go("#/settings")}>到設定管理圖片</button>
  </p>
</div>

{#snippet loginSteps()}
  {#if game === "endfield"}
    <div class="row">
      <label>伺服器
        <select bind:value={provider}>
          <option value="gryphline">國際服（亞服／歐美服）</option>
          <option value="hypergryph">國服（官服／B 服）</option>
        </select>
      </label>
    </div>
  {/if}
  <ol class="steps">
    <li><button onclick={() => api.openExternal(LOGIN[loginProvider])}>開啟登入頁</button><span>在瀏覽器登入你的{game === "arknights" ? "鷹角網路通行證" : "帳號"}。</span></li>
    <li><button onclick={() => api.openExternal(TOKEN[loginProvider])}>開啟憑證頁</button><span>會看到一小段文字，全部複製。</span></li>
    <li class="col">
      <span>貼到這裡，按「加入」。</span>
      <textarea bind:value={accToken} aria-label="貼上憑證頁的整段文字" placeholder="把憑證頁的整段文字貼在這裡" spellcheck="false"></textarea>
    </li>
  </ol>
  <div class="row"><button class="primary" onclick={login} disabled={!accToken.trim() || !!runningJob("login")}>{runningJob("login") ? "加入中…" : "加入"}</button></div>
  <p class="note danger">這段文字（帳號 token）等同登入憑證，不要給任何人。本程式只在這台電腦用它換取抽卡紀錄的授權，並用 Windows 的加密（DPAPI）保存在本機。擔心外洩時，到官方使用者中心登出所有裝置就會失效。</p>
  {#if game === "arknights"}
    <p class="small muted">連線：as.hypergryph.com（換取授權）、binding-api-account-prod.hypergryph.com（查綁定的角色）、ak.hypergryph.com（讀尋訪紀錄，每頁之間會稍等）。這不是官方提供的工具，官方仍可能限制，有帳號風險。做法參考 AceDroidX/arknights-gacha-export 公開的 API 說明，只參考行為、沒有使用其程式碼。</p>
  {/if}
{/snippet}

{#snippet yostarSteps()}
  <div class="row">
    <label>伺服器
      <select bind:value={ysServer}>
        <option value="jp">日服（account.yostar.co.jp）</option>
        <option value="en">國際服・英文（account.yo-star.com）</option>
        <option value="kr">韓服（account.yostar.kr）</option>
      </select>
    </label>
  </div>
  <ol class="steps">
    <li><button onclick={ysOpen}>開啟登入視窗</button><span>在新視窗用 Yostar 帳號登入。帳號與驗證碼由你在官方頁面輸入，程式不讀取。</span></li>
    <li>
      <button class="primary" onclick={ysRead} disabled={!ysStatus?.open || ysBusy}>{ysBusy ? "讀取中…" : "讀取紀錄"}</button>
      <span role="status">{ysStatus?.open ? (ysStatus.loggedIn ? "已登入，會自動開始讀取；沒有開始就按左邊。" : "登入完成後會自動開始；沒有開始就按左邊。") : "先開啟登入視窗。"}</span>
    </li>
  </ol>
  <div class="note small">
    <p><b>怎麼取得：</b>登入視窗只能停在該服的帳號中心網址，碰不到本程式的任何功能，也不能另開視窗（Google、Apple 等第三方登入在這裡不能用，請用信箱驗證碼登入）。登入後，程式讀取這個視窗對帳號中心的登入 cookie，向帳號中心讀取尋訪紀錄，也就是官方頁面「Game Info → Headhunting History」用的同一份資料；每頁之間會稍等，遇到限流（HTTP 429）會放慢重試。</p>
    <p><b>保存與清除：</b>登入 cookie 用 Windows 的加密（DPAPI）存在這台電腦，給「更新紀錄」與開啟時自動更新用；登入視窗的瀏覽資料在資料夾 WebView2-yostar。過期時會請你重新登入。按下面的「清除 Yostar 登入」會一起刪掉。</p>
    <p><b>帳號風險：</b>這不是官方提供的工具，官方仍可能限制。只讀官方頁面本來就會讀的資料，不改動遊戲、不讀記憶體。</p>
    <p class="muted">做法參考 arknights-gacha/Arknights-Global-Gacha-Helper-App 與 Arknights-Global-Gacha-Analyze（MIT）公開的行為，並對照帳號中心公開的網頁程式；沒有使用它們的程式碼。</p>
  </div>
  <div class="row"><button class="ghost" onclick={ysClear}>清除 Yostar 登入</button></div>
{/snippet}

{#snippet hoyoImport(primary: boolean)}
  <p class="small muted">支援 HoYo.Gacha 的資料庫與 UIGF 檔。會依內容自動分到各遊戲帳號，重複的自動略過；來源檔只會被複製後讀取。</p>
  <div class="row">
    {#if hoyoDefault}<button class={{ primary }} onclick={() => importFile("hoyo", true)}>匯入「下載」資料夾裡的 HoYo.Gacha 資料庫</button>{/if}
    <button class={{ primary: primary && !hoyoDefault }} onclick={() => importFile("hoyo")}>選擇 HoYo.Gacha 資料庫…</button>
    <button onclick={() => importFile("uigf")}>選擇 UIGF 檔案…</button>
  </div>
{/snippet}

<Modal title="修改名稱" bind:open={renameOpen}>
  <input bind:value={renameText} maxlength="40" aria-label="名稱" style="width:100%" onkeydown={(e) => e.key === "Enter" && doRename()} />
  {#snippet actions()}<button class="primary" onclick={doRename}>儲存</button>{/snippet}
</Modal>

<Modal title="刪除帳號" bind:open={deleteOpen}>
  <p>確定要刪除「{deleting?.nickname || (gv?.short ?? "") + "帳號"}」以及它的 {fmtInt(deleting?.pullCount ?? 0)} 筆紀錄嗎？</p>
  <p class="small muted">刪掉就救不回來。想留一份的話，先按右上角的「匯出 CSV」。</p>
  {#snippet actions()}<button class="primary danger-bg" onclick={doDelete}>刪除</button>{/snippet}
</Modal>

<style>
  .main { display: grid; gap: 10px; border-color: color-mix(in srgb, var(--gc) 40%, var(--line)); }
  .hero { display: flex; align-items: center; justify-content: space-between; gap: 20px; flex-wrap: wrap; }
  .hero p { margin: 4px 0 0; }
  .note p { margin: 0 0 4px; }
  .note p:last-child { margin: 0; }
  .plain { margin: 6px 0 0; padding-left: 20px; display: grid; gap: 3px; color: var(--text-dim); }
  .steps { margin: 4px 0; padding-left: 22px; display: grid; gap: 8px; }
  .steps li { padding-left: 2px; }
  .steps li > button { margin-right: 10px; min-width: 104px; }
  .steps li.col span { display: block; margin-bottom: 6px; }
  .wide { width: 100%; }
  .details { background: var(--panel2); border-radius: 8px; padding: 8px 10px; display: grid; gap: 4px; white-space: pre-line; }
  .others { display: grid; gap: 8px; }
  .others > p { margin: -4px 0 2px; }
  .others :global(.mig) { border: 0; padding: 0; background: none; }
  .others :global(.mig > h2) { display: none; }
  tr.cur td { background: color-mix(in srgb, var(--accent) 7%, transparent); }
  .acts { text-align: right; white-space: nowrap; }
  .acts button { padding: 2px 8px; font-size: 12px; }
  .foot { margin: 0 2px; }
  :global(.danger-bg) { background: var(--danger-fill) !important; color: #fff !important; }
</style>
