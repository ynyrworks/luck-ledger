<script lang="ts">
  // 紀錄：卡池、稀有度（可一鍵只看最高稀有度）、日期範圍與搜尋四種篩選；虛擬捲動，上萬筆也順。
  import { api } from "../lib/api";
  import { tsToMs } from "../lib/advice";
  import { app, displayName, gameView, go } from "../lib/state.svelte";
  import { fmtInt, fmtTs, tierLabel } from "../lib/format";
  import { filterRecords, type RecordFilter } from "../lib/records";
  import type { Account, RecordRow } from "../lib/types";
  import Avatar from "../charts/Avatar.svelte";

  let { game, account }: { game: string; account: Account | undefined } = $props();
  let gv = $derived(gameView(game));
  let rows = $state<RecordRow[] | null>(null);
  let error = $state("");
  let reload = $state(0);
  let pool = $state("");
  let tier = $state(0);
  let q = $state("");
  let from = $state("");
  let to = $state("");

  $effect(() => {
    void app.dataVersion;
    void reload;
    const id = account?.id;
    if (!id) {
      rows = null;
      return;
    }
    api.records(id).then((r) => { if (account?.id === id) { rows = byTimeDesc(r); error = ""; } }, (e) => (error = e.message));
  });

  /** 後端是一個卡池接一個卡池給的；這裡改成全部依時間新到舊。沒有時間的紀錄跟著它原本的前一筆。 */
  function byTimeDesc(list: RecordRow[]): RecordRow[] {
    let last = Number.MAX_SAFE_INTEGER;
    const keyed = list.map((r, i) => {
      const t = r.timeMs > 0 ? r.timeMs : tsToMs(r.gachaTs);
      if (t > 0) last = t;
      return { r, i, t: t > 0 ? t : last };
    });
    return keyed.sort((a, b) => b.t - a.t || a.i - b.i).map((x) => x.r);
  }

  let pools = $derived.by(() => {
    const seen = new Map<string, string>();
    for (const r of rows ?? []) if (!seen.has(r.poolType)) seen.set(r.poolType, gv?.categories.find((c) => c.nativeType === r.poolType)?.name ?? r.poolType);
    return [...seen.entries()];
  });
  const poolLabel = (r: RecordRow) => r.poolName || pools.find(([t]) => t === r.poolType)?.[1] || "—";
  const nameOf = (r: RecordRow) => displayName(game, r.itemId, r.name);
  let filter = $derived<RecordFilter>({ pool, tier, q, from, to });
  let filtered = $derived(filterRecords(rows ?? [], filter, (r) => (r.timeMs > 0 ? r.timeMs : tsToMs(r.gachaTs)), nameOf));
  let active = $derived(!!(pool || tier || q.trim() || from || to));
  let range = $derived.by(() => {
    const ms = (rows ?? []).map((r) => (r.timeMs > 0 ? r.timeMs : tsToMs(r.gachaTs))).filter((x) => x > 0);
    if (!ms.length) return { min: "", max: "" };
    const d = (x: number) => { const t = new Date(x); return `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, "0")}-${String(t.getDate()).padStart(2, "0")}`; };
    return { min: d(Math.min(...ms)), max: d(Math.max(...ms)) };
  });
  function clear() {
    pool = "";
    tier = 0;
    q = "";
    from = "";
    to = "";
  }
  function lastDays(n: number) {
    const end = range.max ? new Date(range.max + "T00:00:00") : new Date();
    const start = new Date(end.getFullYear(), end.getMonth(), end.getDate() - n + 1);
    const d = (t: Date) => `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, "0")}-${String(t.getDate()).padStart(2, "0")}`;
    from = d(start);
    to = d(end);
  }

  // 虛擬捲動：只畫看得到的列
  const ROW = 44;
  let scrollTop = $state(0);
  let viewH = $state(600);
  let start = $derived(Math.max(0, Math.floor(scrollTop / ROW) - 10));
  let end = $derived(Math.min(filtered.length, Math.ceil((scrollTop + viewH) / ROW) + 10));
  let scroller: HTMLDivElement | undefined = $state();
  $effect(() => {
    void filter;
    if (scroller) scroller.scrollTop = 0;
  });
  const rarityText = (r: RecordRow) => (game === "silverpalace" && r.rarity === 0 ? "3★/4★" : (gv?.tiers.find((t) => t.rank === r.rarity)?.label ?? `${r.rarity}★`));
  const TIERS = $derived([[0, "全部"], [3, `只看${tierLabel(gv, 3)}`], [2, tierLabel(gv, 2)], [1, tierLabel(gv, 1)]] as [number, string][]);
</script>

{#if !account}
  <div class="card empty">
    <h2>還沒有{gv?.short}的紀錄</h2>
    <p class="muted">先到「更新與匯入」加入帳號或匯入紀錄。</p>
    <div class="row acts"><button class="primary" onclick={() => go(`#/g/${game}/data`)}>前往更新與匯入</button></div>
  </div>
{:else if error}
  <div class="card empty" role="alert">
    <h2>紀錄讀不出來</h2>
    <p class="muted">{error}</p>
    <p class="small muted">紀錄還在電腦裡。先再試一次；還是不行的話，重新開啟程式。</p>
    <div class="row acts"><button class="primary" onclick={() => reload++}>再試一次</button></div>
  </div>
{:else if !rows}
  <div class="skeleton" style="height:480px"></div>
{:else if !rows.length}
  <div class="card empty">
    <h2>這個帳號還沒有紀錄</h2>
    <p class="muted">到「更新與匯入」取得紀錄後，會列在這裡。</p>
    <div class="row acts"><button class="primary" onclick={() => go(`#/g/${game}/data`)}>前往更新與匯入</button></div>
  </div>
{:else}
  <section class="card recs" aria-label="抽卡紀錄">
    <div class="filters">
      <span class="seg" role="group" aria-label="稀有度">
        {#each TIERS as [v, label] (v)}<button aria-pressed={tier === v} onclick={() => (tier = v)}>{label}</button>{/each}
      </span>
      <select bind:value={pool} aria-label="卡池">
        <option value="">全部卡池</option>
        {#each pools as [id, name] (id)}<option value={id}>{name}</option>{/each}
      </select>
      <span class="dates">
        <input type="date" bind:value={from} min={range.min} max={to || range.max} aria-label="開始日期" title="開始日期" />
        <span class="muted" aria-hidden="true">–</span>
        <input type="date" bind:value={to} min={from || range.min} max={range.max} aria-label="結束日期" title="結束日期" />
        <button class="ghost q" onclick={() => lastDays(30)} title="最後一筆紀錄往前 30 天">近 30 天</button>
        <button class="ghost q" onclick={() => lastDays(90)} title="最後一筆紀錄往前 90 天">近 90 天</button>
      </span>
      <input id="rec-search" type="search" placeholder="搜尋名稱或卡池（Ctrl+F）" bind:value={q} aria-label="搜尋名稱或卡池" />
      {#if active}<button class="ghost" onclick={clear}>清除篩選</button>{/if}
    </div>
    <div class="count small muted" aria-live="polite">{active ? `符合 ${fmtInt(filtered.length)} 筆（共 ${fmtInt(rows.length)} 筆）` : `共 ${fmtInt(rows.length)} 筆`}，新到舊</div>
    <div class="thead" aria-hidden="true"><span>時間</span><span>名稱</span><span>稀有度</span><span>卡池</span><span>備註</span></div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="body" bind:this={scroller} bind:clientHeight={viewH} onscroll={(e) => (scrollTop = (e.target as HTMLDivElement).scrollTop)} role="list" tabindex="0" aria-label={`紀錄列表，${filtered.length} 筆；用方向鍵或 PageUp、PageDown 捲動`}>
      {#if !filtered.length}
        <div class="nohit">
          <p class="muted">沒有符合條件的紀錄。</p>
          <button onclick={clear}>清除篩選</button>
        </div>
      {/if}
      <div style:height={`${filtered.length * ROW}px`} class="spacer">
        {#each filtered.slice(start, end) as r, i (start + i)}
          <div class="tr t{r.tier}" role="listitem" style:top={`${(start + i) * ROW}px`}>
            <span class="num muted">{fmtTs(r.gachaTs, true)}</span>
            <span class="nm">{#if r.tier >= 2}<Avatar {game} itemId={r.itemId} name={r.name} tier={r.tier} size={30} />{:else}<span class="nopic" aria-hidden="true"></span>{/if}<span class={{ t3: r.tier === 3, t2: r.tier === 2 }}>{nameOf(r)}</span></span>
            <span class="t{r.tier}">{rarityText(r)}</span>
            <span class="pool" title={poolLabel(r)}>{poolLabel(r)}</span>
            <span class="tags">
              {#if r.up === true}<span class="tag up">UP</span>{:else if r.up === false}<span class="tag lose">歪</span>{/if}
              {#if r.isFree}<span class="tag">免費</span>{/if}
              {#if r.isNew}<span class="tag">NEW</span>{/if}
              {#if r.gift}<span class="tag">贈禮</span>{/if}
            </span>
          </div>
        {/each}
      </div>
    </div>
  </section>
{/if}

<style>
  .recs { display: grid; grid-template-rows: auto auto auto 1fr; height: calc(100vh - 196px); min-height: 380px; padding-bottom: 6px; }
  .filters { display: flex; flex-wrap: wrap; gap: 8px 10px; align-items: center; }
  .filters input[type="search"] { width: 210px; flex: 1 1 180px; max-width: 280px; }
  .dates { display: inline-flex; align-items: center; gap: 6px; }
  .dates input { padding: 5px 8px; width: 138px; }
  .q { padding: 4px 8px; font-size: 12.5px; color: var(--text-dim); }
  .count { margin: 8px 2px 6px; }
  .thead, .tr { display: grid; grid-template-columns: 158px minmax(170px, 1.7fr) 64px minmax(110px, 1.1fr) 130px; gap: 10px; align-items: center; padding: 0 10px; }
  .thead { font-size: 12px; color: var(--text-dim); padding-bottom: 6px; border-bottom: 1px solid var(--line); }
  .body { overflow-y: auto; position: relative; border-radius: 0 0 8px 8px; }
  .spacer { position: relative; }
  .tr { position: absolute; left: 0; right: 0; height: 44px; border-bottom: 1px solid color-mix(in srgb, var(--line) 60%, transparent); font-size: 13px; }
  .tr.t3 { background: color-mix(in srgb, var(--gold-fill) 10%, transparent); }
  .tr.t1, .tr.t0 { color: var(--text-dim); }
  .pool { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-dim); }
  .nm { display: flex; align-items: center; gap: 9px; overflow: hidden; white-space: nowrap; }
  .nopic { width: 30px; flex: none; }
  .tags .tag { background: var(--panel3); color: var(--text-dim); margin-left: 0; margin-right: 4px; }
  .tags .tag.up { color: var(--ok); } .tags .tag.lose { color: var(--danger); }
  .nohit { text-align: center; padding: 36px 20px; display: grid; gap: 8px; justify-items: center; }
  @media (max-width: 1150px) { .thead, .tr { grid-template-columns: 138px minmax(140px, 1.6fr) 54px minmax(90px, 1fr) 96px; gap: 8px; } }
</style>
