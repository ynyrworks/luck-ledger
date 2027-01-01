<script lang="ts">
  // 總覽：一眼回答四件事──離保底多近、最近出了什麼、運氣如何、哪款該更新紀錄。
  import { ago, freshness, tsToMs, updatePlan } from "../lib/advice";
  import { actions } from "../lib/keys";
  import { app, cancelUpdate, clearResult, displayName, gameView, go, howToGet, refreshOverview, runningJob, selectAccount, shownGames, staleAware, startUpdate, updateAll, GAME_IDS } from "../lib/state.svelte";
  import { fmtInt, insufficientHint, maskUid, tierLabel } from "../lib/format";
  import type { AccountSummary, GameOverview, PoolBrief } from "../lib/types";
  import Avatar from "../charts/Avatar.svelte";
  import LuckBar from "../charts/LuckBar.svelte";
  import CountUp from "../components/CountUp.svelte";
  import MigrateCard from "../components/MigrateCard.svelte";

  // 只顯示側欄上的遊戲，照使用者排的順序
  let data = $derived.by(() => {
    if (!app.overview) return null;
    const by = new Map(app.overview.map((g) => [g.game, g]));
    return shownGames().map((id) => by.get(id) ?? { game: id, accounts: [], records: 0 });
  });
  let hasAny = $derived(!!data?.some((g) => g.accounts.length));
  let totals = $derived(data ? data.reduce((a, g) => ({ records: a.records + g.records, accounts: a.accounts + g.accounts.length }), { records: 0, accounts: 0 }) : null);

  /** 每款遊戲在總覽上代表的帳號：上次選的那個，沒有就第一個 */
  function primary(g: GameOverview): AccountSummary | undefined {
    const saved = app.settings.lastAccount[g.game];
    return g.accounts.find((a) => a.account.id === saved) ?? g.accounts[0];
  }

  // 最近出金：跨遊戲合併，最新的在前
  let recent = $derived.by(() => {
    const all = (data ?? []).flatMap((g) => g.accounts.flatMap((a) => a.recent.map((r) => ({ ...r, game: g.game, ms: tsToMs(r.gachaTs), acc: a.account.id }))));
    return all.sort((a, b) => b.ms - a.ms).slice(0, 10);
  });

  let autoGames = $derived((data ?? []).filter((g) => updatePlan(g.game, !!gameView(g.game)?.canSync, primary(g)?.account).auto).map((g) => g.game));
  let autoQueue = $derived(app.update.items.filter((i) => i.status !== "skip" || i.msg === "已在手動更新"));
  let staleGames = $derived((data ?? []).filter((g) => { const p = primary(g); return p && staleAware(g.game, freshness(p.account.lastSync, p.latestMs, app.now)).level === "stale"; }).map((g) => g.game));
  const short = (g: string) => gameView(g)?.short ?? g;

  /** 保底還差幾抽；沒有固定保底回傳 -1 */
  const left = (p: PoolBrief) => (p.pityMax > 0 ? Math.max(0, p.pityMax - p.pity) : p.featuredLimit && p.sinceFeatured != null ? Math.max(0, p.featuredLimit - p.sinceFeatured) : -1);
  const cur = (p: PoolBrief) => (p.pityMax > 0 ? p.pity : p.sinceFeatured ?? p.pity);
  const cap = (p: PoolBrief) => (p.pityMax > 0 ? p.pityMax : p.featuredLimit ?? 0);
  const heat = (p: PoolBrief) => (p.softStart && cur(p) >= p.softStart ? "hot" : cap(p) && cur(p) / cap(p) >= 0.6 ? "warm" : "cool");

  $effect(() => {
    actions.sync = () => {
      if (autoGames.length) updateAll();
    };
    return () => {
      actions.sync = () => {};
    };
  });
</script>

<header class="ph">
  <div>
    <h1>總覽</h1>
    <p class="muted small">
      {#if !totals}讀取中…{:else if !hasAny}還沒有紀錄。紀錄只會存在這台電腦，不上傳。{:else}{totals.accounts} 個帳號、{fmtInt(totals.records)} 筆紀錄，全部只存在這台電腦。{/if}
    </p>
  </div>
  {#if hasAny}
    <div class="upd">
      {#if app.update.running}
        <button onclick={cancelUpdate} disabled={app.update.cancelling}>{app.update.cancelling ? "取消中…" : "取消更新"}</button>
      {:else}
        <button class="primary big" onclick={() => updateAll()} disabled={!autoGames.length} title="更新可以直接更新的遊戲（F5）">
          <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true"><path d="M16.5 10a6.5 6.5 0 1 1-2-4.7M16.5 3.5v3.3h-3.3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" /></svg>
          全部更新
        </button>
      {/if}
      <span class="small muted" aria-live="polite">
        {#if app.update.running && app.update.auto}
          開啟時自動更新：{autoQueue.map((i) => `${short(i.game)}${i.status === "run" ? " 更新中…" : i.status === "wait" ? " 等待中" : i.status === "ok" ? (i.added ? ` 新增 ${i.added}` : " ✓") : i.status === "fail" ? " 沒有完成" : i.status === "cancel" ? " 已取消" : ` ${i.msg}`}`).join("、")}
        {:else if !autoGames.length}沒有可以直接更新的遊戲{:else}會更新：{autoGames.map(short).join("、")}{/if}{#if staleGames.length && !(app.update.running && app.update.auto)}・<span class="warn-t">{staleGames.map(short).join("、")}超過一週沒更新</span>{/if}
      </span>
    </div>
  {/if}
</header>

{#if app.overviewError && !data}
  <div class="card empty" role="alert">
    <h2>總覽讀不出來</h2>
    <p class="muted">{app.overviewError}</p>
    <p class="small muted">資料還在電腦裡。先再試一次；還是不行的話，重新開啟程式。</p>
    <div class="row acts"><button class="primary" onclick={refreshOverview}>再試一次</button></div>
  </div>
{:else if !data}
  <div class="skeleton" style="height:118px;margin-bottom:14px"></div>
  <div class="grid"><div class="skeleton" style="height:250px"></div><div class="skeleton" style="height:250px"></div><div class="skeleton" style="height:250px"></div><div class="skeleton" style="height:250px"></div></div>
{:else if !hasAny}
  <section class="card empty hello">
    <svg viewBox="0 0 64 64" width="56" height="56" aria-hidden="true"><rect x="12" y="8" width="40" height="48" rx="6" fill="var(--panel3)" stroke="var(--line-strong)" /><path d="M36 18c.8 7 2.6 8.8 9 10-6.4 1.2-8.2 3-9 10-.8-7-2.6-8.8-9-10 6.4-1.2 8.2-3 9-10z" fill="var(--gold-fill)" /><path d="M20 44h18M20 49h11" stroke="var(--text-faint)" stroke-width="2.4" stroke-linecap="round" /></svg>
    <h2>手帳還是空的</h2>
    <p class="muted">把抽卡紀錄放進來，就能看到離保底多近、最近出了什麼、運氣落在哪裡。</p>
  </section>
  <div class="start">
    <MigrateCard />
    <section class="card" aria-label="挑一款遊戲開始">
      <h2>或挑一款遊戲開始</h2>
      <div class="games">
        <!-- 側欄上還沒有遊戲（全新安裝、也沒偵測到）時列出全部 -->
        {#each data.length ? data : GAME_IDS.map((game) => ({ game })) as g (g.game)}
          <button class="g" style:--gc={`var(--g-${g.game})`} onclick={() => go(`#/g/${g.game}/data`)}>
            <b>{gameView(g.game)?.name}</b>
            <span class="small muted">{howToGet(g.game)}</span>
          </button>
        {/each}
        <button class="g more" onclick={() => go("#/games")}>
          <b>加入其他遊戲</b>
          <span class="small muted">列出所有支援的遊戲</span>
        </button>
      </div>
      <p class="small muted">角色圖片會在有紀錄之後自動在背景補上，不用另外設定。</p>
    </section>
  </div>
{:else}
  <section class="card enter recent" aria-label="最近出金">
    <h2>最近出金</h2>
    {#if !recent.length}
      <p class="muted small">還沒有最高稀有度的紀錄。出了之後會列在這裡。</p>
    {:else}
      <ul class="strip">
        {#each recent as r, i (i)}
          {const gv = $derived(gameView(r.game))}
          {const name = $derived(displayName(r.game, r.itemId, r.name))}
          <li style:--gc={`var(--g-${r.game})`} style:animation-delay={`${i * 45}ms`}>
            <a href={`#/g/${r.game}/stats`} onclick={() => selectAccount(r.game, r.acc)} title={`${gv?.short}・${r.pool}・${r.isFree ? "免費抽出" : `第 ${r.pity} 抽`}`}>
              <span class="pic"><Avatar game={r.game} itemId={r.itemId} {name} size={52} /><i class="gdot" aria-hidden="true">{gv?.short.slice(0, 1)}</i></span>
              <b>{name}</b>
              <span class="small muted">{#if r.isFree}免費{:else}<span class="num">{r.pity}</span> 抽{/if}{#if r.hasUp && r.up === true}<span class="tag up">UP</span>{:else if r.hasUp && r.up === false}<span class="tag lose">歪</span>{/if}<span class="faint">・{ago(r.ms, app.now)}</span></span>
            </a>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <div class="grid">
    {#each data as g, i (g.game)}
      {const gv = $derived(gameView(g.game))}
      {const s = $derived(primary(g))}
      {const plan = $derived(updatePlan(g.game, !!gv?.canSync, s?.account))}
      {const res = $derived(app.lastResult[g.game])}
      {const busy = $derived(!!runningJob("sync", g.game) || !!runningJob("silver", g.game))}
      <section class="card enter game atmo" data-game={g.game} style:--gc={`var(--g-${g.game})`} style:animation-delay={`${90 + i * 70}ms`} aria-label={gv?.name}>
        <div class="gh">
          <a class="title" href={`#/g/${g.game}/stats`}><span class="badge" aria-hidden="true">{gv?.short.slice(0, 1)}</span><h2>{gv?.name ?? g.game}</h2></a>
          {#if s}
            {const f = $derived(staleAware(g.game, freshness(s.account.lastSync, s.latestMs, app.now)))}
            <div class="fresh">
              <span class={["small", f.level === "stale" ? "warn-t" : "muted"]}>{f.level === "stale" ? `${f.text}，該更新了` : f.text}</span>
              {#if plan.auto}
                <button class="mini" onclick={() => startUpdate(s.account)} disabled={busy || app.update.running}>{busy ? "更新中…" : "更新"}</button>
              {:else if g.game === "silverpalace"}
                <button class="mini" onclick={() => go(`#/g/${g.game}/data`)} title="白銀之城要自己按「一鍵讀取」，不會自動執行">去讀取</button>
              {:else}
                <button class="mini" onclick={() => go(`#/g/${g.game}/data`)} title={plan.reason}>{g.game === "endfield" || g.game === "arknights" || g.game === "arknights_yostar" ? "去登入" : gv?.sync === "importOnly" ? "去匯入" : "去設定"}</button>
              {/if}
            </div>
          {/if}
        </div>

        {#if !s}
          <div class="none">
            <p class="muted small">{howToGet(g.game)}。</p>
            <button onclick={() => go(`#/g/${g.game}/data`)}>開始</button>
          </div>
        {:else}
          {#if res && res.status !== "ok"}
            <div class={["note small res", { danger: res.status === "fail" }]} role="status">
              <span><b>{res.status === "cancel" ? "更新已取消" : "剛才沒有更新成功"}</b>{res.status === "fail" ? `：${res.msg}` : ""}<br />{res.hint}</span>
              <button class="ghost" onclick={() => clearResult(g.game)} aria-label="關閉這則說明">✕</button>
            </div>
          {:else if res}
            <div class="small ok" role="status">✓ 剛更新完：{res.msg}</div>
          {/if}

          <a class="body" href={`#/g/${g.game}/stats`} onclick={() => selectAccount(g.game, s.account.id)} aria-label={`查看${gv?.short}統計`}>
            <div class="pities">
              {#each s.pools.filter((p) => cap(p) > 0).slice(0, 3) as p (p.poolType)}
                <div class="pity {heat(p)}">
                  <div class="pl"><span class="pn">{p.name}</span><span class="rem small muted">{left(p) === 0 ? "下一抽保底" : `再 ${left(p)} 抽保底`}{p.featuredLimit && p.pityMax <= 0 ? "（限定）" : ""}</span><span class="num"><b><CountUp value={cur(p)} /></b> / {cap(p)}</span></div>
                  <div class="pbar" role="img" aria-label={`${p.name}已墊 ${cur(p)} 抽，保底 ${cap(p)}`}>
                    <i style:width={`${Math.min(100, (cur(p) / cap(p)) * 100)}%`}></i>
                    {#if p.softStart}<u style:left={`${(p.softStart / cap(p)) * 100}%`} title={`第 ${p.softStart} 抽起機率提高`}></u>{/if}
                  </div>
                </div>
              {/each}
              {#if !s.pools.some((p) => cap(p) > 0)}<p class="small muted">這些卡池沒有固定保底。</p>{/if}
            </div>
            <div class="side">
              <div class="luck">
                <div class="row between"><span class="small muted lk" title={s.grade ? (s.gradePrimary ? `評價取自${s.gradePool}` : `主要卡池樣本不足，評價取自${s.gradePool}`) : ""}>運氣{s.grade && s.gradePool ? `・${s.gradePool}` : ""}</span>{#if s.grade}<span class="grade {s.grade.key}">{s.grade.label}</span>{:else}<span class="grade">{gv?.rated === false ? "不評價" : "樣本不足"}</span>{/if}</div>
                {#if s.grade && s.luck != null}<LuckBar luck={s.luck} grade={s.grade.key} compact /><span class="small faint">贏過約 {s.luck.toFixed(0)}% 的理論抽卡者</span>{:else}<span class="small faint">{gv?.rated === false ? "官方沒有公開機率" : insufficientHint(g.game, true)}</span>{/if}
              </div>
              <div class="kpis">
                <div><b class="num"><CountUp value={s.total} /></b><span>總抽數</span></div>
                <div><b class="num t3"><CountUp value={s.golds} /></b><span>{tierLabel(gv, 3)}</span></div>
                <div><b class="num">{s.avgGold ? s.avgGold.toFixed(1) : "—"}</b><span>平均幾抽出</span></div>
              </div>
            </div>
          </a>
          {#if g.accounts.length > 1}
            <div class="others small">
              <span class="muted">其他帳號：</span>
              {#each g.accounts.filter((a) => a.account.id !== s.account.id) as o (o.account.id)}
                <button class="mini" onclick={() => { selectAccount(g.game, o.account.id); }}>{o.account.nickname || maskUid(o.account.roleId || o.account.uid, app.settings.maskUid)}・{fmtInt(o.total)} 抽</button>
              {/each}
            </div>
          {/if}
        {/if}
      </section>
    {/each}
  </div>
{/if}

<style>
  .ph { display: flex; justify-content: space-between; align-items: center; gap: 16px; margin-bottom: 14px; flex-wrap: wrap; }
  .upd { display: grid; justify-items: end; gap: 4px; }
  .upd button { display: inline-flex; align-items: center; gap: 8px; }
  .hello { padding: 26px 20px 22px; margin-bottom: var(--gap); }
  .start { display: grid; gap: var(--gap); max-width: 900px; margin: 0 auto; }
  .games { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: 10px; margin: 10px 0; }
  .g.more { border-left-style: dashed; border-left-color: var(--line-strong); }
  .g { display: grid; gap: 4px; text-align: left; white-space: normal; border-left: 4px solid var(--gc); padding: 12px; background: var(--panel2); }
  .recent { margin-bottom: var(--gap); padding: 12px 16px 8px; }
  /* 只顯示一列放得下的數量：多出來的會排到高度為 0 的第二列而被隱藏 */
  .strip { list-style: none; margin: 4px 0 0; padding: 2px; display: grid; grid-template-columns: repeat(auto-fill, minmax(112px, 1fr)); grid-template-rows: auto; grid-auto-rows: 0; column-gap: 6px; overflow: hidden; }
  .strip li { animation: pop var(--t-slow) cubic-bezier(.2, 1.25, .4, 1) both; min-width: 0; }
  .strip a { display: grid; justify-items: center; gap: 1px; text-decoration: none; color: var(--text); padding: 6px 4px; border-radius: 12px; text-align: center; transition: background var(--t-fast); }
  .strip a:hover { background: var(--panel2); }
  .strip a:focus-visible { outline-offset: -2px; }
  .strip a > .small { white-space: nowrap; max-width: 100%; overflow: hidden; text-overflow: ellipsis; }
  .strip b { font-size: 13px; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin-top: 4px; }
  .pic { position: relative; display: grid; }
  .gdot { position: absolute; right: -4px; bottom: -2px; width: 19px; height: 19px; border-radius: 6px; display: grid; place-items: center; font-style: normal; font-size: 10.5px; font-weight: 700;
    background: var(--gc); color: var(--panel); border: 2px solid var(--panel); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 400px), 1fr)); gap: var(--gap); }
  .game { display: grid; gap: 10px; align-content: start; border-top: 3px solid var(--gc); padding: 13px 16px 14px; }
  .gh { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .title { display: flex; align-items: center; gap: 9px; color: var(--text); text-decoration: none; min-width: 0; }
  .title:hover h2 { text-decoration: underline; }
  .title h2 { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .badge { width: 26px; height: 26px; border-radius: 8px; display: grid; place-items: center; font-weight: 700; font-size: 13px; background: var(--gc); color: var(--panel); flex: none; }
  .fresh { display: flex; align-items: center; gap: 8px; flex: none; }
  .mini { padding: 3px 10px; font-size: 12.5px; }
  .none { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 6px 0; }
  .body { display: grid; grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr); gap: 16px; text-decoration: none; color: var(--text); border-radius: 10px; padding: 4px; margin: -4px; }
  .body:hover { background: color-mix(in srgb, var(--panel2) 70%, transparent); }
  .pities { display: grid; gap: 10px; align-content: start; }
  .pity { display: grid; gap: 4px; }
  .pl { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: baseline; gap: 8px; }
  .pn { font-size: 13.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .rem { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pl b { font-size: 17px; }
  .pbar { position: relative; height: 8px; background: var(--line); border-radius: 4px; }
  .pbar i { display: block; height: 100%; border-radius: 4px; background: var(--gc); animation: fill var(--t-slow) var(--ease) both; transform-origin: left; }
  .pity.hot .pbar i { background: var(--danger-fill); }
  .pbar u { position: absolute; top: -2px; width: 2px; height: 12px; background: var(--text-dim); border-radius: 1px; }
  .pity.hot .pl b { color: var(--danger); }
  .side { display: grid; gap: 10px; align-content: start; }
  .luck { display: grid; gap: 5px; background: var(--panel2); border-radius: 10px; padding: 8px 10px; }
  .lk { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .luck .row { flex-wrap: nowrap; }
  .kpis { display: grid; grid-template-columns: repeat(3, auto); justify-content: space-between; gap: 6px; }
  .kpis div { display: grid; }
  .kpis b { font-size: 17px; }
  .kpis span { font-size: 11px; color: var(--text-dim); white-space: nowrap; }
  .others { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; border-top: 1px solid var(--line); padding-top: 8px; }
  .hello svg { margin-bottom: 6px; }
  .note { margin: 0; }
  .res { display: flex; gap: 8px; align-items: flex-start; justify-content: space-between; }
  .res button { padding: 0 6px; font-size: 12px; flex: none; }
  @keyframes pop { from { opacity: 0; transform: translateY(8px) scale(.9); } }
  @keyframes fill { from { transform: scaleX(0); } }
</style>
