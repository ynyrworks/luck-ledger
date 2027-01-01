<script lang="ts">
  // 運氣評價：「你」「玩家平均」「理論值」並列。評等只用官方機率的理論分布；玩家平均照網站公開數字，保留來源註記。
  // part="head"：評等、百分位與一句話（重要的先看）；part="detail"：對照表、來源與計算依據（收合）。
  import { api } from "../lib/api";
  import { gameView } from "../lib/state.svelte";
  import { dash, fmtInt, pct, tierLabel } from "../lib/format";
  import type { PlayerAvg, PoolStats } from "../lib/types";
  import LuckBar from "../charts/LuckBar.svelte";

  let { game, p, part }: { game: string; p: PoolStats; part: "head" | "detail" } = $props();
  let gv = $derived(gameView(game));
  let t3 = $derived(tierLabel(gv, 3));
  let r = $derived(p.rating);
  let list = $derived(p.players ?? []);
  let featured = $derived(game === "silverpalace" && !!p.featuredLimit);
  let theoryAvg = $derived(r && !featured ? r.expected : 0);
  let win = $derived(r?.win);
  const shortSite = (s: string) => String(s || "").split("（")[0];

  type Row = { name: string; me: string; pl: (x: PlayerAvg) => string; th: string };
  let rows = $derived.by(() => {
    const out: Row[] = [
      { name: `平均出${t3}抽數`, me: dash(p.avgSix), pl: (x) => (x.avgPity ? x.avgPity.toFixed(1) : "—"), th: theoryAvg ? theoryAvg.toFixed(1) : "—" },
      { name: `${t3}出率`, me: pct(p.six, p.total, 2), pl: (x) => (x.rate ? x.rate.toFixed(2) + "%" : "—"), th: theoryAvg ? (100 / theoryAvg).toFixed(2) + "%" : "—" },
    ];
    if (list.some((x) => x.winRate || x.winText) || (win && win.trials)) {
      const meWin = win && win.trials ? pct(win.wins, win.trials) : p.hasUp && (p.upWinRate ?? 0) > 0 ? (p.upWinRate ?? 0).toFixed(1) + "%" : "—";
      out.push({ name: featured ? "限定五星占比" : "不歪率", me: meWin, pl: (x) => (x.winRate ? x.winRate.toFixed(2) + "%" : x.winText || "—"), th: win && win.p ? (win.p * 100).toFixed(0) + "%" : "—" });
    }
    return out;
  });
  function open(url: string) {
    api.openExternal(url).catch(() => {});
  }
  const KEY = "ratingDetailOpen";
  let openDetail = $state(typeof localStorage !== "undefined" && localStorage.getItem(KEY) === "1");
</script>

{#if part === "head"}
  <div class="rate">
    {#if !r}
      <p class="small muted">此卡池沒有可用的官方機率模型，不評價。</p>
    {:else}
      <div class="hd">
        {#if r.grade}<span class="grade big {r.grade.key}">{r.grade.label}</span>{:else}<span class="grade big">樣本不足</span>{/if}
        <div class="who">
          <b>{r.target}運氣</b>
          <span><span class="theory" title="依官方機率算出的理論分布，不是玩家實際平均">理論值</span>{#if r.grade}<span class="small muted">百分位 {r.luck.toFixed(0)}</span>{/if}</span>
        </div>
      </div>
      {#if r.grade}<LuckBar luck={r.luck} grade={r.grade.key} />{/if}
      <p class="small">{r.comment}</p>
      {#if r.notice}
        <p class="small notice" role="note">{r.notice}{#if r.links?.length}<button class="link" onclick={() => open(r.links![0].url)}>看官方公告</button>{/if}</p>
      {/if}
    {/if}
  </div>
{:else if list.length || r || p.playersNote}
  <details class="fold" bind:open={openDetail} ontoggle={() => localStorage.setItem(KEY, openDetail ? "1" : "0")}>
    <summary>和玩家平均、理論值比一比{list.length ? "" : "（計算依據）"}</summary>
    {#if list.length}
      <div class="cmpw">
        <table class="cmp">
          <thead>
            <tr><th></th><th>你</th>{#each list as x (x.site)}<th>玩家平均<small>{shortSite(x.site)}</small></th>{/each}<th>理論值<small>官方機率</small></th></tr>
          </thead>
          <tbody>
            {#each rows as row (row.name)}
              <tr><td>{row.name}</td><td class="me num">{row.me}</td>{#each list as x (x.site)}<td class="num">{row.pl(x)}</td>{/each}<td class="num">{row.th}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
      <details class="src">
        <summary>玩家平均的來源與樣本</summary>
        {#each list as x (x.site)}
          <div>
            {x.site}：{x.scope}；樣本 {x.players ? fmtInt(x.players) + " 人" : x.playersText || "未標明"}{x.pulls ? `、${fmtInt(x.pulls)} 抽` : ""}；
            {x.dataDate ? `資料擷取 ${x.dataDate}，` : ""}{x.date} 查詢。{x.winText ? `不歪率 ${x.winText}。` : ""}{x.note ?? ""}
            <button class="link" onclick={() => open(x.url)}>{x.url}</button>
          </div>
        {/each}
        {#if featured}<div>理論值是限定五星的間隔；網站的平均是任意五星，因此限定的理論欄留空。</div>{/if}
        <div>玩家平均來自公開追蹤網站，樣本是自願上傳紀錄的玩家，不代表全體；評等仍以官方機率的理論值計算。</div>
      </details>
    {:else if p.playersNote}
      <p class="src">玩家平均：{p.playersNote}{#if p.playersNoteUrl}<button class="link" onclick={() => open(p.playersNoteUrl!)}>{p.playersNoteUrl}</button>{/if}</p>
    {/if}

    {#if r}
      <details class="src">
        <summary>計算依據</summary>
        {#if r.method === "window"}
          <div>樣本：從可確定的起點算起 {fmtInt(r.pulls ?? 0)} 抽（最後一次之後還沒出的抽數也算），出了 {r.hits ?? 0} 次{r.target}{r.insufficient ? "" : `，理論平均 ${(r.expectedHits ?? 0).toFixed(1)} 次`}{r.hits ? `；平均 ${r.mean.toFixed(1)} 抽一次（理論期望 ${r.expected.toFixed(1)} 抽）` : `；理論期望 ${r.expected.toFixed(1)} 抽一次`}。</div>
          <div>起點：{r.windowNote}</div>
          <div>方法：和「同樣抽了這麼多抽」的理論抽卡者比。出的次數多比較歐；次數一樣時，最後一次之後墊得越久，代表前面出得越快，也算比較歐。還沒出的抽數也算進去，所以抽數少的人不會因為只有短的間隔完成而被評得太歐。至少要 {r.minPulls} 抽（一輪保底）才評價。</div>
        {:else}
          <div>樣本：{r.samples} 次完整間隔（目前墊的抽數不算）{r.samples ? `，你的平均 ${r.mean.toFixed(1)} 抽` : ""}；理論期望 {r.expected.toFixed(1)} 抽。</div>
        {/if}
        <div>模型：{r.note}</div>
        <div>機率來源：{r.source}（{r.sourceDate}）。評等用官方機率的理論分布計算{list.length ? "；玩家平均只並列參考，因為自願上傳的樣本有偏差" : ""}。</div>
        {#each r.links ?? [] as l (l.url)}
          <div><button class="link" onclick={() => open(l.url)}>{l.label}</button></div>
        {/each}
      </details>
    {/if}
  </details>
{/if}

<style>
  .rate { background: var(--panel2); border-radius: 10px; padding: 12px 14px; display: grid; gap: 4px; align-content: start; }
  .hd { display: flex; align-items: center; gap: 12px; }
  .grade.big { font-size: 17px; padding: 5px 14px; }
  .who { display: grid; gap: 2px; }
  .who > span { display: flex; gap: 8px; align-items: center; }
  .theory { font-size: 11px; color: var(--ok); border: 1px solid color-mix(in srgb, var(--ok) 45%, transparent); border-radius: 4px; padding: 0 5px; }
  p { margin: 2px 0 0; }
  .cmpw { overflow-x: auto; }
  .cmp { font-size: 12.5px; }
  .cmp th, .cmp td { padding: 5px 8px; text-align: right; white-space: nowrap; }
  .cmp th:first-child, .cmp td:first-child { text-align: left; color: var(--text-dim); }
  .cmp th small { display: block; font-weight: 400; color: var(--text-faint); font-size: 10.5px; }
  .cmp td.me { color: var(--text); font-weight: 700; }
  .src { font-size: 12px; color: var(--text-dim); line-height: 1.55; margin-top: 6px; }
  .src > div { margin-top: 4px; }
  .link { font-size: 12px; }
  .notice { color: var(--text); border-left: 3px solid var(--warn); padding-left: 8px; }
  .notice .link { margin-left: 6px; }
</style>
