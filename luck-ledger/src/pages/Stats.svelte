<script lang="ts">
  // 統計：最上面是結論（運氣、最近出金、稀有度比例），接著一次看一個卡池，最後是趨勢。
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { app, displayName, gameView, go } from "../lib/state.svelte";
  import { fillTrend, fmtInt, insufficientHint, pct, tierLabel } from "../lib/format";
  import { rarityParts } from "../lib/rarity";
  import type { Account, AccountStats, PoolStats } from "../lib/types";
  import Donut from "../charts/Donut.svelte";
  import Stacked from "../charts/Stacked.svelte";
  import Avatar from "../charts/Avatar.svelte";
  import LuckBar from "../charts/LuckBar.svelte";
  import CountUp from "../components/CountUp.svelte";
  import PoolCard from "../components/PoolCard.svelte";

  let { game, account }: { game: string; account: Account | undefined } = $props();
  let gv = $derived(gameView(game));
  let data = $state<AccountStats | null>(null);
  let loading = $state(false);
  let error = $state("");
  let reload = $state(0);
  let trendMode: "months" | "days" = $state((localStorage.getItem("trendMode") as "months" | "days") || "months");
  let picked = $state(untrack(() => sessionStorage.getItem(`pool:${game}`)) ?? "");

  $effect(() => {
    void app.dataVersion;
    void reload;
    const id = account?.id;
    if (!id) {
      data = null;
      return;
    }
    loading = true;
    api.accountStats(id).then(
      (d) => { if (account?.id === id) { data = d; error = ""; } },
      (e) => (error = e.message),
    ).finally(() => (loading = false));
  });

  let pools = $derived(data?.pools ?? []);
  let pool = $derived(pools.find((p) => p.poolType === picked) ?? pools[0]);
  let total = $derived(pools.reduce((a, p) => a + p.total, 0));
  let golds = $derived(pools.reduce((a, p) => a + p.six, 0));
  // 綜合評價：後端依共用規則挑好的（優先主要限定角色池），和總覽卡片是同一個
  let head = $derived(data?.headline ?? null);
  let recent = $derived(pools.flatMap((p) => p.sixList.map((s) => ({ ...s, pool: p.name, hasUp: p.hasUp === true }))).sort((a, b) => String(a.gachaTs).localeCompare(String(b.gachaTs))).slice(-6).reverse());
  let parts = $derived(
    rarityParts({
      labels: [tierLabel(gv, 3), tierLabel(gv, 2), tierLabel(gv, 1)],
      top: golds, mid: pools.reduce((a, p) => a + p.five, 0), low: pools.reduce((a, p) => a + p.four, 0), total,
      unknownLabel: game === "silverpalace" ? "3★ 或 4★" : "其他",
    }),
  );
  let buckets = $derived(fillTrend(data?.trend, trendMode).map((b) => ({ key: b.key, parts: [b.t3, b.t2, b.t1, b.t0] })));
  let series = $derived([
    { label: tierLabel(gv, 3), color: "var(--gold-fill)" },
    { label: tierLabel(gv, 2), color: "var(--purple-fill)" },
    { label: tierLabel(gv, 1), color: "var(--blue-fill)" },
    { label: "未知", color: "var(--text-faint)" },
  ]);

  const cap = (p: PoolStats) => (p.pityMax > 0 ? p.pityMax : p.featuredLimit ?? 0);
  const cur = (p: PoolStats) => (p.pityMax > 0 ? p.pity : p.sinceFeatured ?? p.pity);
  function pick(t: string) {
    picked = t;
    sessionStorage.setItem(`pool:${game}`, t);
  }
  function poolKey(e: KeyboardEvent) {
    const i = pools.findIndex((p) => p.poolType === pool?.poolType);
    const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!d || !pools.length) return;
    e.preventDefault();
    const to = pools[(i + d + pools.length) % pools.length];
    pick(to.poolType);
    requestAnimationFrame(() => document.getElementById(`pool-${to.poolType}`)?.focus());
  }
  function setTrend(m: "months" | "days") {
    trendMode = m;
    localStorage.setItem("trendMode", m);
  }
</script>

{#if !account}
  <div class="card empty">
    <h2>還沒有{gv?.short}的紀錄</h2>
    <p class="muted">{game === "endfield" ? "加入帳號後就能一鍵更新，也可以搬入舊版的紀錄。" : game === "silverpalace" ? "在遊戲登入後按一鍵讀取，或匯入備份。" : "先匯入既有紀錄建立帳號，之後就能從遊戲直接更新。"}</p>
    <div class="row acts"><button class="primary" onclick={() => go(`#/g/${game}/data`)}>前往更新與匯入</button></div>
  </div>
{:else if error}
  <div class="card empty" role="alert">
    <h2>統計讀不出來</h2>
    <p class="muted">{error}</p>
    <p class="small muted">紀錄還在電腦裡。先再試一次；還是不行的話，重新開啟程式。</p>
    <div class="row acts"><button class="primary" onclick={() => reload++}>再試一次</button></div>
  </div>
{:else if !data}
  <div class="stack"><div class="skeleton" style="height:170px"></div><div class="skeleton" style="height:64px"></div><div class="skeleton" style="height:340px"></div></div>
{:else if !pools.length}
  <div class="card empty">
    <h2>這個帳號還沒有紀錄</h2>
    <p class="muted">{gv?.canSync ? "按右上角的「更新紀錄」（F5）取得紀錄。" : "到「更新與匯入」讀取或匯入紀錄。"}</p>
    <div class="row acts"><button class="primary" onclick={() => go(`#/g/${game}/data`)}>前往更新與匯入</button></div>
  </div>
{:else}
  <div class={["stack", { dim: loading }]}>
    <section class="card enter hero" aria-label="摘要">
      <div class="score">
        {#if head}
          <div class="small muted">綜合評價（{head.poolName}）</div>
          <div class="big"><span class="grade {head.grade.key}">{head.grade.label}</span></div>
          <LuckBar luck={head.luck} grade={head.grade.key} compact />
          <div class="small muted">理論值・百分位 {head.luck.toFixed(0)}</div>
          {#if !head.primary && pools[0] && pools[0].poolType !== head.poolType}<div class="small faint">{pools[0].name}樣本不足，改看這個池</div>{/if}
        {:else}
          <div class="small muted">運氣評價</div>
          {#if gv?.rated === false}
            <div class="big"><span class="grade">不評價</span></div>
            <div class="small muted">官方沒有公開機率</div>
          {:else}
            <div class="big"><span class="grade">樣本不足</span></div>
            <div class="small muted">{insufficientHint(game)}</div>
          {/if}
        {/if}
      </div>
      <div class="mid">
        <div class="sum">共 <b class="num"><CountUp value={total} /></b> 抽，{tierLabel(gv, 3)} <b class="t3 num"><CountUp value={golds} /></b> 個（{pct(golds, total)}）</div>
        {#if recent.length}
          <div class="small muted">最近出{tierLabel(gv, 3)}</div>
          <ul class="faces">
            {#each recent as s, i (i)}
              {const nm = $derived(displayName(game, s.itemId, s.name))}
              <li title={`${nm}・${s.pool}${s.isFree ? "・免費" : `・${s.pity} 抽`}`} style:animation-delay={`${120 + i * 50}ms`}>
                <Avatar {game} itemId={s.itemId} name={nm} size={44} />
                <span class="fn">{nm}</span>
                <span class="small muted num">{s.isFree ? "免費" : `${s.pity} 抽`}{#if s.hasUp && s.up === false}<span class="tag lose">歪</span>{/if}</span>
              </li>
            {/each}
          </ul>
        {:else}
          <div class="small muted">還沒抽到{tierLabel(gv, 3)}。</div>
        {/if}
      </div>
      <Donut {parts} center={fmtInt(total)} sub="總抽數" aria="稀有度占比" size={104} />
    </section>

    <div class="ptabs" role="tablist" aria-label="卡池">
      {#each pools as p (p.poolType)}
        {const on = $derived(p.poolType === pool?.poolType)}
        <button role="tab" id={`pool-${p.poolType}`} aria-selected={on} tabindex={on ? 0 : -1} class={{ on }} onclick={() => pick(p.poolType)} onkeydown={poolKey}>
          <span class="pn">{p.name}</span>
          <span class="pm">
            {#if cap(p) > 0}<span class="num"><b>{cur(p)}</b> / {cap(p)}</span>{:else}<span class="num"><b>{p.pity}</b> 抽未出</span>{/if}
            {#if p.rating?.grade}<span class="grade {p.rating.grade.key}">{p.rating.grade.label}</span>{/if}
          </span>
          {#if cap(p) > 0}<span class="pb" aria-hidden="true"><i style:width={`${Math.min(100, (cur(p) / cap(p)) * 100)}%`}></i></span>{/if}
        </button>
      {/each}
    </div>

    {#if pool}
      {#key pool.poolType}
        <div role="tabpanel" aria-labelledby={`pool-${pool.poolType}`}><PoolCard {game} p={pool} /></div>
      {/key}
    {/if}

    <section class="card enter" aria-label="抽卡趨勢">
      <div class="row between">
        <h2>抽卡趨勢<span class="small muted hintall">（所有卡池）</span></h2>
        <span class="seg" role="group" aria-label="趨勢單位">
          <button aria-pressed={trendMode === "months"} onclick={() => setTrend("months")}>每月</button>
          <button aria-pressed={trendMode === "days"} onclick={() => setTrend("days")}>每日（近 90 天）</button>
        </span>
      </div>
      {#if buckets.length}
        {#key trendMode}<Stacked {buckets} {series} aria="抽卡趨勢" short={(k) => (trendMode === "days" ? k.slice(5) : k)} />{/key}
        {#if data.trend.unknown}<p class="small muted">另有 {data.trend.unknown} 抽沒有時間，未列入。</p>{/if}
      {:else}
        <p class="muted small">這些紀錄沒有時間，畫不出趨勢。</p>
      {/if}
    </section>
  </div>
{/if}

<style>
  .dim { opacity: .75; transition: opacity var(--t-fast); }
  .hero { display: grid; grid-template-columns: 168px minmax(0, 1fr) auto; gap: 20px; align-items: center; }
  .score { text-align: center; border-right: 1px solid var(--line); padding-right: 18px; display: grid; gap: 6px; }
  .big .grade { font-size: 20px; padding: 5px 16px; }
  .mid { display: grid; gap: 8px; min-width: 0; }
  .sum { font-size: 15px; }
  .sum b { font-size: 19px; }
  /* 只顯示一列放得下的數量（多的排到高度 0 的第二列） */
  .faces { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(84px, 1fr)); grid-template-rows: auto; grid-auto-rows: 0; column-gap: 6px; overflow: hidden; max-width: 620px; }
  .faces li { display: grid; justify-items: center; gap: 1px; text-align: center; min-width: 0; animation: pop var(--t-slow) cubic-bezier(.2, 1.25, .4, 1) both; }
  .ptabs button:focus-visible { outline-offset: 1px; }
  .fn { font-size: 12px; font-weight: 600; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin-top: 3px; }
  .ptabs { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(0, 1fr); gap: 8px; }
  .ptabs button { display: grid; gap: 5px; text-align: left; padding: 9px 12px; border-radius: 12px; background: var(--panel); white-space: normal; min-width: 0; }
  .ptabs button.on { border-color: var(--gc); box-shadow: inset 0 0 0 1px var(--gc); background: color-mix(in srgb, var(--gc) 9%, var(--panel)); }
  .pn { font-weight: 650; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pm { display: flex; justify-content: space-between; align-items: center; gap: 6px; font-size: 12px; color: var(--text-dim); }
  .pm b { font-size: 15px; color: var(--text); }
  .pb { height: 4px; background: var(--line); border-radius: 2px; overflow: hidden; }
  .pb i { display: block; height: 100%; background: var(--gc); border-radius: 2px; }
  .hintall { font-weight: 400; margin-left: 6px; }
  @keyframes pop { from { opacity: 0; transform: translateY(6px) scale(.9); } }
</style>
