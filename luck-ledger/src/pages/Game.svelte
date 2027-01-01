<script lang="ts">
  // 單一遊戲：四款遊戲同一個版型（標頭、三個分頁），只換主色與底紋。
  import { api } from "../lib/api";
  import { freshness, updatePlan } from "../lib/advice";
  import { actions } from "../lib/keys";
  import { accountsOf, app, clearResult, currentAccountId, gameView, go, runningJob, selectAccount, staleAware, startUpdate, toast, type Tab } from "../lib/state.svelte";
  import { fmtInt, maskUid, serverLabel } from "../lib/format";
  import Stats from "./Stats.svelte";
  import Records from "./Records.svelte";
  import Data from "./Data.svelte";
  import ShareDialog from "../components/ShareDialog.svelte";

  let { game, tab }: { game: string; tab: Tab } = $props();
  let gv = $derived(gameView(game));
  let accs = $derived(accountsOf(game));
  let accId = $derived(currentAccountId(game));
  let acc = $derived(accs.find((a) => a.id === accId));
  let busy = $derived(!!runningJob("sync", game, accId) || !!runningJob("silver", game));
  let plan = $derived(updatePlan(game, !!gv?.canSync, acc));
  let latestMs = $derived(app.overview?.find((g) => g.game === game)?.accounts.find((a) => a.account.id === accId)?.latestMs ?? 0);
  let fresh = $derived(acc ? staleAware(game, freshness(acc.lastSync, latestMs, app.now)) : null);
  let res = $derived(app.lastResult[game]);
  let sharing = $state(false);

  function update() {
    if (acc && plan.auto) {
      startUpdate(acc);
      return;
    }
    // 白銀之城一律到該頁自己按；其他情況（沒有帳號、沒有保存登入）也是到那裡處理
    go(`#/g/${game}/data`);
    if (acc && game !== "silverpalace" && gv?.sync !== "importOnly") toast("要先重新登入才能更新", "info", plan.reason);
  }

  async function exportCsv() {
    if (!acc) return;
    try {
      const r = await api.exportCsv(acc.id);
      if (r) toast(`已匯出 ${fmtInt(r.count)} 筆`, "ok", r.path);
    } catch (e) {
      toast("匯出沒有完成", "err", (e as Error).message);
    }
  }

  $effect(() => {
    actions.sync = update;
    actions.exportCsv = exportCsv;
    return () => {
      actions.sync = () => {};
      actions.exportCsv = () => {};
    };
  });

  const TABS: [Tab, string][] = [["stats", "統計"], ["records", "紀錄"], ["data", "更新與匯入"]];
  function tabKey(e: KeyboardEvent) {
    const i = TABS.findIndex(([id]) => id === tab);
    const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    const to = e.key === "Home" ? 0 : e.key === "End" ? TABS.length - 1 : d ? (i + d + TABS.length) % TABS.length : -1;
    if (to < 0) return;
    e.preventDefault();
    go(`#/g/${game}/${TABS[to][0]}`);
    requestAnimationFrame(() => document.getElementById(`tab-${TABS[to][0]}`)?.focus());
  }
</script>

<div class="gamepage" style:--gc={`var(--g-${game})`}>
  <header class="gh atmo" data-game={game}>
    <div class="t">
      <span class="badge" aria-hidden="true">{gv?.short.slice(0, 1)}</span>
      <div class="tt">
        <h1>{gv?.name ?? game}</h1>
        {#if fresh}<span class={["small", fresh.level === "stale" ? "warn-t" : "muted"]}>{fresh.level === "stale" ? `${fresh.text}，該更新了` : fresh.text}</span>{:else}<span class="small muted">還沒有帳號</span>{/if}
      </div>
      {#if accs.length > 1}
        <select aria-label="帳號" value={accId} onchange={(e) => selectAccount(game, Number((e.target as HTMLSelectElement).value))}>
          {#each accs as a (a.id)}
            <option value={a.id}>{a.nickname || maskUid(a.roleId || a.uid, app.settings.maskUid)}・{serverLabel(a)}</option>
          {/each}
        </select>
      {:else if acc}
        <span class="who small muted">{acc.nickname || maskUid(acc.roleId || acc.uid, app.settings.maskUid)}・{serverLabel(acc)}</span>
      {/if}
    </div>
    <div class="row">
      {#if acc}
        <button class="sharebtn" id="share-btn" onclick={() => (sharing = true)} disabled={!acc.pullCount} title={acc.pullCount ? "把成績做成圖片，下載或分享到社群" : "還沒有紀錄"}>
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><path d="M8 1.5v8.5M4.8 4.6 8 1.5l3.2 3.1M3 8.5v5h10v-5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" /></svg>分享
        </button>
        <button onclick={exportCsv} title="匯出 CSV（Ctrl+E）">匯出 CSV</button>
      {/if}
      <button class="primary" onclick={update} disabled={busy} title={plan.auto ? "更新紀錄（F5）" : game === "silverpalace" ? "到「更新與匯入」自己按一鍵讀取" : plan.reason}>
        {busy ? "更新中…" : plan.auto ? "更新紀錄" : game === "silverpalace" ? "去讀取紀錄" : gv?.sync === "importOnly" ? "匯入紀錄" : acc ? "重新登入" : "開始"}
      </button>
    </div>
  </header>

  {#if res && res.status !== "ok"}
    <div class={["note res", { danger: res.status === "fail" }]} role="alert">
      <span><b>{res.status === "cancel" ? "已取消" : game === "silverpalace" ? "剛才沒有讀取成功" : "剛才沒有更新成功"}</b>{res.status === "fail" ? `：${res.msg}` : ""}<br />{res.hint}</span>
      <span class="row">
        {#if plan.auto}<button onclick={update} disabled={busy}>再試一次</button>{/if}
        <button class="ghost" onclick={() => clearResult(game)}>知道了</button>
      </span>
    </div>
  {/if}

  <div class="tabs" role="tablist" aria-label={`${gv?.short ?? ""}分頁`}>
    {#each TABS as [id, label], i (id)}
      <a role="tab" id={`tab-${id}`} href={`#/g/${game}/${id}`} aria-selected={tab === id} tabindex={tab === id ? 0 : -1} class={{ on: tab === id }} title={`${label}（Ctrl+${i + 1}）`} onkeydown={tabKey}>{label}</a>
    {/each}
  </div>

  <ShareDialog bind:open={sharing} {game} account={acc} />

  {#key tab}
    <div role="tabpanel" aria-labelledby={`tab-${tab}`} class="pagein">
      {#if tab === "stats"}
        <Stats {game} account={acc} />
      {:else if tab === "records"}
        <Records {game} account={acc} />
      {:else}
        <Data {game} account={acc} />
      {/if}
    </div>
  {/key}
</div>

<style>
  .gh { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; padding: 14px 18px; border-radius: 14px; border: 1px solid var(--line);
    background: linear-gradient(100deg, color-mix(in srgb, var(--gc) 17%, var(--panel)) 0%, var(--panel) 58%); }
  .t { display: flex; align-items: center; gap: 12px; min-width: 0; }
  .badge { width: 40px; height: 40px; border-radius: 12px; display: grid; place-items: center; font-weight: 700; font-size: 19px; background: var(--gc); color: var(--panel); flex: none; }
  .tt { display: grid; gap: 1px; }
  .who { padding-left: 4px; }
  select { max-width: 260px; }
  .sharebtn { display: inline-flex; align-items: center; gap: 6px; border-color: color-mix(in srgb, var(--gc) 55%, var(--line)); background: color-mix(in srgb, var(--gc) 14%, var(--panel3)); font-weight: 600; }
  .sharebtn:hover:not(:disabled) { background: color-mix(in srgb, var(--gc) 24%, var(--panel3)); }
  .res { display: flex; gap: 12px; align-items: center; justify-content: space-between; margin-top: 10px; white-space: pre-line; }
  .res .row { flex: none; }
  .tabs { display: flex; gap: 4px; border-bottom: 1px solid var(--line); margin: 12px 0 16px; }
  .tabs a { padding: 9px 16px; color: var(--text-dim); text-decoration: none; border-bottom: 2px solid transparent; margin-bottom: -1px; border-radius: 8px 8px 0 0; }
  .tabs a:hover { color: var(--text); background: var(--panel2); }
  .tabs a.on { color: var(--text); border-bottom-color: var(--gc); font-weight: 650; }
</style>
