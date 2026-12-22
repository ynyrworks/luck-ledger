<script lang="ts">
  // 搬入舊紀錄：自動找到舊版（單檔版）的資料庫，預覽筆數後一鍵搬入。來源只複製後讀取，不會被改動；重複搬入會自動略過。
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { app, gameView, onJobDone, runningJob, toast } from "../lib/state.svelte";
  import { fmtInt } from "../lib/format";
  import type { Candidate, Preview } from "../lib/types";

  let { compact = false, ondone }: { compact?: boolean; ondone?: (r: Record<string, unknown>) => void } = $props();
  let cands = $state<Candidate[]>([]);
  let chosen = $state("");
  let preview = $state<Preview | null>(null);
  let previewErr = $state("");
  let copyIcons = $state(true);
  let detecting = $state(true);
  let result = $state<Record<string, unknown> | null>(null);
  let job = $derived(runningJob("go-import"));

  async function choose(path: string) {
    chosen = path;
    preview = null;
    previewErr = "";
    try {
      const r = await api.goPreview(path);
      preview = r.preview;
      if (!cands.some((c) => c.path === path)) cands = [...cands, r.candidate];
    } catch (e) {
      previewErr = (e as Error).message;
    }
  }

  async function pick() {
    const p = await api.pickFile("go").catch(() => null);
    if (p) choose(p);
  }

  async function run() {
    result = null;
    try {
      await api.goImport(chosen, copyIcons);
    } catch (e) {
      toast("沒辦法開始搬入", "err", (e as Error).message);
    }
  }

  onMount(() => {
    api.goCandidates().then((c) => {
      cands = c;
      detecting = false;
      if (c[0]) choose(c[0].path);
    }, () => (detecting = false));
    return onJobDone((j) => {
      if (j.kind === "go-import" && !j.error) {
        result = j.result as Record<string, unknown>;
        ondone?.(result);
      }
    });
  });
  let cand = $derived(cands.find((c) => c.path === chosen));
  let total = $derived(preview ? Object.values(preview.records).reduce((a, b) => a + b, 0) : 0);
  let usable = $derived(!!preview && preview.kind !== "unknown" && preview.kind !== "tauri");
  const fmtSize = (n: number) => (n > 1 << 20 ? (n / (1 << 20)).toFixed(1) + " MB" : Math.ceil(n / 1024) + " KB");
  const addedTotal = (r: Record<string, unknown>) => Object.values((r.added ?? {}) as Record<string, number>).reduce((a, b) => a + b, 0);
</script>

<section class={["card mig", { compact }]} aria-label="搬入舊紀錄">
  <h2>{compact ? "搬入舊版程式的紀錄" : "搬入舊紀錄"}</h2>
  {#if detecting}
    <div class="skeleton" style="height:64px"></div>
  {:else}
    {#if result}
      <div class="note info" role="status">
        <b class="ok">搬好了。</b>新增 {fmtInt(addedTotal(result))} 筆{addedTotal(result) === 0 ? "（這些紀錄之前都搬過了）" : ""}{result.iconsCopied ? `，圖片 ${result.iconsCopied} 張` : ""}。
      </div>
    {:else if usable && preview}
      <p class="lead">找到舊版程式的紀錄，共 <b class="num">{fmtInt(total)}</b> 筆{cand?.iconsDir && copyIcons ? "，旁邊的角色圖片也會一起搬" : ""}：</p>
      <div class="chips">
        {#each Object.entries(preview.records) as [g, n] (g)}
          <span class="chip" style:--gc={`var(--g-${g})`}><i aria-hidden="true"></i>{gameView(g)?.short ?? g} <b class="num">{fmtInt(n)}</b> 筆</span>
        {/each}
      </div>
    {:else if !cands.length}
      <p class="muted">沒有自動找到舊版程式的資料。如果你有舊的資料庫檔，可以自己選。</p>
    {/if}
    {#if previewErr}<p class="small err" role="alert">讀不了這個檔案：{previewErr}。請確認選的是舊版程式的資料庫（.db）。</p>{/if}
    {#if preview?.kind === "unknown"}<p class="small err" role="alert">這個檔案不是認得的抽卡資料庫。請選舊版程式 data 資料夾裡的 .db 檔。</p>{/if}
    {#if preview?.kind === "tauri"}<p class="small muted">這是更早的桌面版資料庫：請到終末地的「更新與匯入」→「其他方式」匯入到指定帳號。</p>{/if}
    {#if job}
      <div class="small muted" aria-live="polite">{job.stage}{job.total ? `・${fmtInt(job.done)} / ${fmtInt(job.total)}` : ""}</div>
      <div class={["prog", { indet: !job.total }]}><i style:width={job.total ? `${Math.round((job.done / job.total) * 100)}%` : undefined}></i></div>
    {/if}
    <div class="row">
      {#if usable && !result}
        <button class="primary big" disabled={!!job} onclick={run}>{job ? "搬入中…" : "搬進來"}</button>
      {/if}
      {#if job}<button onclick={() => api.jobCancel(job.id)}>取消</button>{/if}
      <button class={{ ghost: usable }} onclick={pick} disabled={!!job}>{cands.length ? "選別的檔案…" : "選擇資料庫檔…"}</button>
    </div>
    <details class="small">
      <summary>會動到原本的檔案嗎？</summary>
      <p class="muted">不會。程式只把來源複製到暫存資料夾後讀取（連同還沒寫回的部分），原檔不會被修改，暫存用完就刪。重複搬入會自動略過已有的紀錄。新舊兩種資料格式都支援。</p>
      {#if cands.length}
        <div class="list" role="radiogroup" aria-label="找到的資料庫">
          {#each cands as c (c.path)}
            <label class={["cand", { on: chosen === c.path }]}>
              <input type="radio" name="gocand" checked={chosen === c.path} onchange={() => choose(c.path)} />
              <span class="grow"><code>{c.path}</code><br /><span class="muted">{fmtSize(c.size)}・修改於 {c.modified}{c.iconsDir ? "・旁邊有圖片" : ""}</span></span>
            </label>
          {/each}
        </div>
      {/if}
      {#if cand?.iconsDir}
        <label><input type="checkbox" bind:checked={copyIcons} /> 一併搬入旁邊的角色圖片</label>
      {/if}
      {#if app.info}<p class="faint">新資料放在 <code>{app.info.dataDir}</code></p>{/if}
    </details>
  {/if}
</section>

<style>
  .mig { display: grid; gap: 10px; }
  .lead { margin: 0; font-size: 15px; }
  .chips { display: flex; flex-wrap: wrap; gap: 8px; }
  .chip { display: inline-flex; align-items: center; gap: 6px; background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; padding: 4px 10px; }
  .chip i { width: 9px; height: 9px; border-radius: 3px; background: var(--gc); }
  .list { display: grid; gap: 6px; margin: 6px 0; }
  .cand { display: flex; gap: 10px; align-items: flex-start; background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; padding: 8px 10px; cursor: pointer; }
  .cand.on { border-color: var(--accent); }
  .cand input { margin-top: 3px; }
  code { word-break: break-all; }
</style>
