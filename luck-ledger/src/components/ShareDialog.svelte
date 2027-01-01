<script lang="ts">
  // 分享視窗：先看預覽，再選下載、複製或分享到社群。預覽就是要存出去的那張圖（同一份 PNG）。
  // 社群網站的分享網址都不能自動附上本機圖片：先把圖片複製到剪貼簿，再打開發文頁，請使用者自己貼上。
  import { api } from "../lib/api";
  import { app, displayName, gameView, iconSrc } from "../lib/state.svelte";
  import { buildCard, runCopy, runSave, runShare, SIZES, TARGETS, type CardTheme, type Layout, type ShareMsg, type TargetInfo } from "../lib/sharecard";
  import { loadImages, renderCard, type Images, type Rendered } from "../lib/sharedraw";
  import type { Account, AccountStats } from "../lib/types";

  let { open = $bindable(false), game, account }: { open?: boolean; game: string; account: Account | undefined } = $props();

  let dlg: HTMLDialogElement | undefined = $state();
  let layout = $state<Layout>(localStorage.getItem("shareLayout") === "landscape" ? "landscape" : "portrait");
  let theme = $state<CardTheme>("dark");
  let showName = $state(false);
  let stats = $state.raw<AccountStats | null>(null);
  let statsFor = $state(0);
  let imgs = $state.raw<Images | null>(null);
  let out = $state.raw<Rendered | null>(null);
  let failed = $state("");
  let busy = $state("");
  let msg = $state<ShareMsg | null>(null);

  let gv = $derived(gameView(game));
  let summary = $derived(app.overview?.find((g) => g.game === game)?.accounts.find((a) => a.account.id === account?.id));
  let nickname = $derived((summary?.account.nickname ?? "").trim());
  let card = $derived(
    summary && statsFor === account?.id
      ? buildCard({ game, gv, summary, stats, showName, name: (id, n) => displayName(game, id, n), icon: (id, n) => iconSrc(game, id, n) })
      : null,
  );
  let ready = $derived(!!summary && statsFor === account?.id);
  let iconKey = $derived(card ? card.faces.map((f) => f.icon).join("|") : "");

  $effect(() => {
    if (!dlg) return;
    if (open && !dlg.open) {
      theme = document.documentElement.dataset.theme === "light" ? "light" : "dark";
      showName = false;
      msg = null;
      failed = "";
      dlg.showModal();
    }
    if (!open && dlg.open) dlg.close();
  });

  // 開啟時讀一次統計（期間與最快／最久出金用）；讀不到就只少這兩項，卡片照樣能做
  $effect(() => {
    const id = account?.id;
    if (!open || !id) return;
    void app.dataVersion;
    api.accountStats(id).then(
      (s) => { if (account?.id === id) { stats = s; statsFor = id; } },
      () => { if (account?.id === id) { stats = null; statsFor = id; } },
    );
  });

  // 角色圖片：只在清單改變時重新載入
  $effect(() => {
    const key = iconKey;
    if (!open || !ready) return;
    let alive = true;
    imgs = null;
    loadImages(key ? key.split("|") : []).then((m) => { if (alive) imgs = m; });
    return () => { alive = false; };
  });

  // 產生圖片（版型、顏色、是否顯示名稱改變時重畫）
  $effect(() => {
    const c = card;
    const l = layout;
    const t = theme;
    const m = imgs;
    if (!open || !c || !m) return;
    let alive = true;
    out = null;
    failed = "";
    renderCard(c, l, t, m).then(
      (r) => { if (alive) out = r; },
      (e) => { if (alive) failed = (e as Error).message || "圖片產生失敗"; },
    );
    return () => { alive = false; };
  });

  function setLayout(l: Layout) {
    layout = l;
    msg = null;
    localStorage.setItem("shareLayout", l);
  }
  function setTheme(t: CardTheme) {
    theme = t;
    msg = null;
  }

  async function run(id: string, f: () => Promise<ShareMsg>) {
    if (!out || busy) return;
    busy = id;
    try {
      msg = await f();
    } finally {
      busy = "";
    }
  }
  const save = () => run("save", () => runSave(() => api.shareSave(out!.bytes, game, layout)));
  const copy = () => run("copy", () => runCopy(() => api.shareCopy(out!.bytes)));
  const shareTo = (t: TargetInfo) => {
    const c = card;
    if (c) run(t.id, () => runShare(t, () => api.shareCopy(out!.bytes), () => api.shareOpen(t.id, c.share)));
  };

  const sizeText = (l: Layout) => `${SIZES[l].w}×${SIZES[l].h}`;
</script>

<dialog bind:this={dlg} onclose={() => (open = false)} aria-labelledby="share-title" class="share">
  <div class="head">
    <h2 id="share-title">分享{gv?.short ?? ""}的成績</h2>
    <button class="ghost" id="share-close" onclick={() => (open = false)} aria-label="關閉">關閉</button>
  </div>
  <div class="body">
    <div class={["preview", layout]} data-state={out ? "ready" : failed ? "failed" : "loading"} data-noimg={out?.noImages ? "1" : "0"}>
      {#if ready && !card}
        <div class="empty-p"><b>還沒有紀錄</b><span class="small muted">這個帳號還沒有抽卡紀錄，沒有東西可以分享。先到「更新與匯入」取得紀錄。</span></div>
      {:else if failed}
        <div class="empty-p" role="alert"><b>圖片產生失敗</b><span class="small muted">{failed}</span></div>
      {:else if out}
        <img src={out.dataUrl} alt={`分享卡片預覽（${layout === "portrait" ? "直式" : "橫式"}）`} draggable="false" />
      {:else}
        <div class="skeleton ph" aria-label="正在產生圖片"></div>
      {/if}
    </div>

    <div class="side">
      <div class="opt">
        <span class="small muted">版型</span>
        <span class="seg" role="group" aria-label="版型">
          <button id="share-layout-portrait" aria-pressed={layout === "portrait"} onclick={() => setLayout("portrait")}>直式</button>
          <button id="share-layout-landscape" aria-pressed={layout === "landscape"} onclick={() => setLayout("landscape")}>橫式</button>
        </span>
        <span class="small faint">{layout === "portrait" ? `適合手機、限時動態（${sizeText("portrait")}）` : `適合貼文、Discord（${sizeText("landscape")}）`}</span>
      </div>
      <div class="opt">
        <span class="small muted">顏色</span>
        <span class="seg" role="group" aria-label="顏色">
          <button id="share-theme-dark" aria-pressed={theme === "dark"} onclick={() => setTheme("dark")}>深色</button>
          <button id="share-theme-light" aria-pressed={theme === "light"} onclick={() => setTheme("light")}>淺色</button>
        </span>
      </div>
      {#if nickname}
        <label class="small name"><input type="checkbox" id="share-name" bind:checked={showName} />在圖片上顯示帳號名稱「{nickname}」</label>
      {/if}

      <div class="acts">
        <button class="primary" id="share-save" onclick={save} disabled={!out || !!busy}>{busy === "save" ? "存檔中…" : "下載圖片"}</button>
        <button id="share-copy" onclick={copy} disabled={!out || !!busy}>{busy === "copy" ? "複製中…" : "複製圖片"}</button>
      </div>

      <div class="social">
        <span class="small muted">分享到（會先複製圖片）</span>
        <div class="grid">
          {#each TARGETS as t (t.id)}
            <button id={`share-to-${t.id}`} class={["sns", t.id]} onclick={() => shareTo(t)} disabled={!out || !!busy} title={t.opens ? `複製圖片並打開 ${t.label}` : `複製圖片（${t.label} 沒有分享網址）`}>
              <i aria-hidden="true"></i>{busy === t.id ? "處理中…" : t.label}
            </button>
          {/each}
        </div>
      </div>

      <div class={["status", msg?.kind ?? ""]} role="status" aria-live="polite">
        {#if msg}{msg.text}{:else if out?.noImages}<span class="muted">角色圖片無法放進圖片，改用名字的第一個字。</span>{/if}
      </div>

      <p class="small faint fine">圖片只在這台電腦產生，不會上傳，也不含 UID 或帳號。按社群按鈕只會打開該網站的發文頁，要不要發文由你決定。</p>
    </div>
  </div>
</dialog>

<style>
  dialog.share { background: var(--panel); color: var(--text); border: 1px solid var(--line-strong); border-radius: 16px; padding: 16px 20px 18px; width: min(980px, 96vw); max-height: 96vh; box-shadow: var(--shadow); }
  dialog.share[open] { animation: pop var(--t-mid) var(--ease) both; }
  dialog.share::backdrop { background: var(--scrim); }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 12px; }
  .body { display: grid; grid-template-columns: minmax(0, 1fr) 330px; gap: 20px; align-items: start; }
  .preview { height: min(560px, calc(96vh - 110px)); min-height: 320px; display: flex; align-items: center; justify-content: center; background: var(--bg); border: 1px solid var(--line); border-radius: 12px; padding: 12px; overflow: hidden; }
  .preview img { max-width: 100%; max-height: 100%; min-width: 0; min-height: 0; object-fit: contain; display: block; border-radius: 10px; box-shadow: 0 6px 24px #0005; }
  .ph { width: 58%; height: 86%; }
  .preview.landscape .ph { width: 92%; height: 52%; }
  .empty-p { display: grid; gap: 6px; text-align: center; max-width: 340px; }
  .side { display: grid; gap: 14px; align-content: start; }
  .opt { display: grid; gap: 5px; justify-items: start; }
  .name { align-items: flex-start; line-height: 1.5; }
  .name input { margin-top: 2px; flex: none; }
  .acts { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .acts button { padding: 9px 12px; font-size: 14px; }
  .social { display: grid; gap: 6px; }
  .grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; }
  .sns { display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 8px 6px; }
  .sns i { width: 9px; height: 9px; border-radius: 50%; background: var(--sc); flex: none; }
  .sns.line { --sc: #06c755; } .sns.facebook { --sc: #1877f2; } .sns.x { --sc: var(--text); } .sns.threads { --sc: var(--text-dim); } .sns.discord { --sc: #5865f2; }
  .status { min-height: 44px; font-size: 13px; line-height: 1.55; padding: 8px 10px; border-radius: 8px; background: var(--panel2); color: var(--text-dim); }
  .status.ok { color: var(--ok); border-left: 3px solid var(--ok); }
  .status.err { color: var(--danger); border-left: 3px solid var(--danger); }
  .status.info { border-left: 3px solid var(--accent); }
  .fine { margin: 0; line-height: 1.55; }
  @media (max-width: 860px) {
    .body { grid-template-columns: 1fr; }
    .preview { height: 44vh; }
  }
  @keyframes pop { from { opacity: 0; transform: translateY(8px) scale(.98); } }
</style>
