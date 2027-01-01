<script lang="ts">
  // 單一卡池：保底、關鍵數字與運氣評價在最上面；出金清單與圖表其次；對照表、來源與各期卡池收合。
  import { displayName, gameView } from "../lib/state.svelte";
  import { dash, fmtInt, fmtTs, pct, pityClass, tierLabel } from "../lib/format";
  import type { PoolStats } from "../lib/types";
  import Gauge from "../charts/Gauge.svelte";
  import Bars from "../charts/Bars.svelte";
  import Histogram from "../charts/Histogram.svelte";
  import Donut from "../charts/Donut.svelte";
  import Avatar from "../charts/Avatar.svelte";
  import CountUp from "./CountUp.svelte";
  import RatingBlock from "./RatingBlock.svelte";

  let { game, p }: { game: string; p: PoolStats } = $props();
  const SHOW = 12;
  let gv = $derived(gameView(game));
  let t3 = $derived(tierLabel(gv, 3));
  let up = $derived(p.hasUp === true);
  let silverFeatured = $derived(game === "silverpalace" && !!p.featuredLimit);
  let golds = $derived(p.sixList.slice().reverse());
  let showAll = $state(false);
  let exp = $derived(p.rating?.expected ?? 0);
  let win = $derived(p.rating?.win);
  const nameOf = (s: { itemId?: string; name: string }) => displayName(game, s.itemId, s.name);

  let bars = $derived(
    p.sixList.map((s) => ({
      value: s.pity,
      label: nameOf(s),
      color: up && s.up === false ? "var(--danger-fill)" : "var(--gold-fill)",
      dashed: s.isFree,
      title: `${nameOf(s)}：${s.isFree ? "免費抽出" : s.pity + " 抽"}${up ? (s.up === true ? "（UP）" : s.up === false ? "（歪）" : "") : ""}・${fmtTs(s.gachaTs)}`,
    })),
  );
  let lines = $derived.by(() => {
    const l: { value: number; text: string; cls: "hard" | "exp" }[] = [];
    if (p.pityMax) l.push({ value: p.pityMax, text: `保底 ${p.pityMax}`, cls: "hard" });
    if (p.rating && !silverFeatured) l.push({ value: p.rating.expected, text: `理論期望 ${p.rating.expected.toFixed(1)}`, cls: "exp" });
    return l;
  });
  let bins = $derived.by(() => {
    const r = p.rating;
    const iv = r ? r.intervals ?? [] : p.sixList.filter((s) => !s.isFree && s.pity > 0).map((s) => s.pity);
    if (!iv.length) return [];
    const pmf = r?.pmf?.length ? r.pmf : null;
    const hard = pmf ? pmf.length : Math.max(p.pityMax, ...iv);
    const out = [];
    for (let b = 0; b < Math.ceil(hard / 10); b++) {
      const lo = b * 10 + 1, hi = Math.min(hard, (b + 1) * 10);
      const count = iv.filter((v) => v >= lo && v <= hi).length;
      let expect: number | null = null;
      if (pmf) {
        expect = 0;
        for (let k = lo; k <= hi; k++) expect += pmf[k - 1] || 0;
        expect *= iv.length;
      }
      out.push({ lo, hi, count, expect });
    }
    return out;
  });
  let gaugeVal = $derived(p.pityMax > 0 ? p.pity : p.featuredLimit && p.sinceFeatured != null ? p.sinceFeatured : -1);
  let gaugeMax = $derived(p.pityMax > 0 ? p.pityMax : p.featuredLimit ?? 0);
  let unknownTier = $derived(game === "silverpalace" ? p.total - p.six - p.five - p.four : 0);
  let left = $derived(gaugeMax > 0 && gaugeVal >= 0 ? Math.max(0, gaugeMax - gaugeVal) : -1);
</script>

<section class="card enter pool" aria-label={p.name}>
  <div class="top">
    <div class="pity">
      {#if gaugeVal >= 0 && gaugeMax > 0}
        <Gauge value={gaugeVal} max={gaugeMax} soft={p.rating?.softStart ?? 0} label={p.name} size={116} />
        <div class="small muted ptx">{left === 0 ? "下一抽保底" : `最多再 ${left} 抽保底`}</div>
      {:else}
        <div class="nogauge"><b class="num"><CountUp value={p.pity} /></b><span class="small muted">連續未出{t3}<br />（此池無固定保底）</span></div>
      {/if}
    </div>
    <div class="nums">
      <div class="kv">
        <div><b class="num"><CountUp value={p.total} /></b><span>總抽數{p.free ? `（免費 ${p.free}）` : ""}</span></div>
        <div><b class="num t3"><CountUp value={p.six} /></b><span>{t3}・{pct(p.six, p.total)}</span></div>
        <div><b class="num">{dash(p.avgSix)}</b><span>平均幾抽出{t3}</span></div>
        {#if up}
          <div><b class="num">{p.upWinRate ? p.upWinRate.toFixed(1) + "%" : "—"}</b><span>不歪率</span></div>
        {/if}
      </div>
      <p class="small muted sub">
        {tierLabel(gv, 2)} <b class="t2 num">{fmtInt(p.five)}</b>（{pct(p.five, p.total)}）{#if !(p.four === 0 && unknownTier > 0)}・{tierLabel(gv, 1)} <b class="t1 num">{fmtInt(p.four)}</b>（{pct(p.four, p.total)}）{/if}{#if up}・UP 平均 <b class="num">{dash(p.upAvg)}</b> 抽{/if}
      </p>
      {#if p.pityMax <= 0}
        <p class="small muted sub">連續未出{t3}只計已匯入的紀錄。</p>
      {/if}
      {#if p.featuredLimit}
        <p class="small muted sub">當期限定五星保底 {p.featuredLimit} 抽，同類限時池繼承。{p.sinceFeatured == null ? "缺少明確的限定五星起點。" : `上次限定五星後已記錄 ${p.sinceFeatured} 抽。`}</p>
      {/if}
      {#if unknownTier > 0}
        <p class="small muted sub">另有 {unknownTier} 抽未區分 3★、4★，各星級比例只計已知結果。</p>
      {/if}
    </div>
    <RatingBlock {game} {p} part="head" />
  </div>

  <div>
    <h3>抽到的{t3}（新到舊）</h3>
    <div class="golds">
      {#if !golds.length}<span class="muted small">還沒抽到{t3}。</span>{/if}
      {#each showAll ? golds : golds.slice(0, SHOW) as s, i (i)}
        {const cls = $derived(pityClass(s.pity, exp, p.pityMax, s.isFree))}
        <span class={["gold", { free: s.isFree }]} title={`${s.poolName}・${fmtTs(s.gachaTs)}`} style:animation-delay={`${Math.min(i * 28, 420)}ms`}>
          <Avatar {game} itemId={s.itemId} name={s.name} size={34} />
          <span>
            <span class="nm">{nameOf(s)}</span>{#if up && s.up === true}<span class="tag up">UP</span>{:else if up && s.up === false}<span class="tag lose">歪</span>{/if}
            <br /><span class="pt">{#if s.isFree}免費{:else}<b class={cls}>{s.pity}</b> 抽{/if}</span>
          </span>
        </span>
      {/each}
      {#if golds.length > SHOW}
        <button class="ghost small" onclick={() => (showAll = !showAll)} aria-expanded={showAll}>{showAll ? "收合" : `再看 ${golds.length - SHOW} 個`}</button>
      {/if}
    </div>
  </div>

  {#if bars.length || bins.length || (win && win.trials > 0)}
    <div class="charts">
      {#if bars.length}
        <div class="box wide"><h3>每次出{t3}用了幾抽（舊→新）</h3><Bars items={bars} max={p.pityMax} {lines} aria="每次出金抽數" /></div>
      {/if}
      {#if bins.length}
        <div class="box">
          <h3>{p.rating && silverFeatured ? "限定五星間隔" : `出${t3}抽數`}分布{#if p.rating?.pmf?.length}<span class="theory">綠線＝理論次數</span>{/if}</h3>
          <Histogram {bins} aria="出金抽數分布" />
          {#if p.rating?.method === "window"}<p class="small faint">只畫已經完成的間隔；還在墊的抽數沒畫進來，抽數少時會偏向短的間隔。評價另外把它算進去。</p>{/if}
        </div>
      {/if}
      {#if win && win.trials > 0}
        {const labels = $derived(win.label === "限定" ? ["限定", "非限定"] : ["不歪", "歪"])}
        <div class="box">
          <h3>{win.label === "限定" ? "限定／非限定" : "歪／不歪"}{#if win.p}<span class="theory">理論 {(win.p * 100).toFixed(0)}%</span>{/if}</h3>
          <Donut parts={[{ label: labels[0], value: win.wins, color: "var(--ok-fill)" }, { label: labels[1], value: win.trials - win.wins, color: "var(--danger-fill)" }]} center={pct(win.wins, win.trials)} sub={labels[0] + "率"} aria={labels.join("／")} size={96} />
          <p class="small">{#if win.p}{#if win.grade}<span class="grade {win.grade.key}">{win.grade.label}</span>{:else}<span class="grade">樣本不足</span>{/if} {/if}{win.comment}</p>
        </div>
      {/if}
    </div>
  {/if}

  <RatingBlock {game} {p} part="detail" />

  {#if p.banners.length > 1}
    <details class="fold">
      <summary>各期卡池（{p.banners.length}）</summary>
      <div class="banners small">
        {#each p.banners as b (b.poolId)}<div><span class="muted">{b.poolName || b.poolId}</span><span class="num">{b.pulls} 抽</span><span class="num t3">{t3} ×{b.six}</span></div>{/each}
      </div>
    </details>
  {/if}
</section>

<style>
  .pool { display: grid; gap: 14px; container-type: inline-size; }
  .top { display: grid; grid-template-columns: auto minmax(0, 1fr) minmax(280px, 380px); gap: 20px; align-items: center; }
  .pity { display: grid; justify-items: center; gap: 4px; }
  .ptx { text-align: center; }
  .nogauge { width: 116px; display: grid; justify-items: center; text-align: center; gap: 2px; }
  .nogauge b { font-size: 30px; }
  .nums { display: grid; gap: 4px; min-width: 0; }
  .kv { display: grid; grid-template-columns: repeat(auto-fit, minmax(96px, 1fr)); gap: 8px 14px; }
  .kv div { display: grid; }
  .kv b { font-size: 24px; line-height: 1.15; }
  .kv span { font-size: 11.5px; color: var(--text-dim); }
  .sub { margin: 0; }
  h3 { margin-bottom: 8px; }
  .charts { display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); gap: 12px; }
  .box { background: var(--panel2); border-radius: 10px; padding: 10px 12px; display: grid; gap: 6px; align-content: start; min-width: 0; }
  .box h3 { margin: 0; }
  .theory { font-weight: 400; color: var(--ok); font-size: 11px; margin-left: 8px; }
  .golds { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .gold { display: inline-flex; align-items: center; gap: 7px; background: var(--panel2); border: 1px solid color-mix(in srgb, var(--gold-fill) 38%, var(--line)); border-radius: 999px; padding: 3px 12px 3px 3px; line-height: 1.25;
    animation: pop var(--t-slow) cubic-bezier(.2, 1.3, .4, 1) both; }
  .gold.free { border-style: dashed; }
  .nm { color: var(--gold); font-weight: 700; font-size: 12.5px; }
  .pt { font-size: 11.5px; color: var(--text-dim); }
  .pt b.lo { color: var(--ok); } .pt b.hi { color: var(--danger); }
  .banners { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 2px 18px; }
  .banners div { display: grid; grid-template-columns: 1fr auto auto; gap: 10px; padding: 3px 0; border-bottom: 1px solid var(--line); }
  @keyframes pop { from { opacity: 0; transform: scale(.85); } }
  @container (max-width: 860px) {
    .top { grid-template-columns: auto minmax(0, 1fr); }
    .top :global(.rate) { grid-column: 1 / -1; }
  }
</style>
