<script lang="ts">
  // 出金動畫：更新後多了最高稀有度時，在畫面上方亮出來。點一下或按 Esc 關閉，幾秒後自己收起。
  // 動畫關閉時只是安靜地出現（app.css 會停用所有 animation）。
  import { app, dismissReveal, displayName, gameView } from "../lib/state.svelte";
  import { tierLabel } from "../lib/format";
  import Avatar from "../charts/Avatar.svelte";
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && app.reveals.length) app.reveals = []; }} />

<div class="reveals" aria-live="polite">
  {#each app.reveals as r, i (r.id)}
    {const gv = $derived(gameView(r.game))}
    {const name = $derived(displayName(r.game, r.gold.itemId, r.gold.name))}
    <button class="rv" style:--gc={`var(--g-${r.game})`} style:animation-delay={`${i * 140}ms`} onclick={() => dismissReveal(r.id)} title="點一下關閉">
      <span class="halo" style:animation-delay={`${i * 140 + 120}ms`}><Avatar game={r.game} itemId={r.gold.itemId} {name} size={60} /></span>
      <span class="tx">
        <small>出{tierLabel(gv, 3)}了・{gv?.short}</small>
        <b>{name}</b>
        <span class="sub">{r.gold.pool}・{r.gold.isFree ? "免費抽出" : `第 ${r.gold.pity} 抽`}{#if r.gold.hasUp && r.gold.up === true}<span class="tag up">UP</span>{:else if r.gold.hasUp && r.gold.up === false}<span class="tag lose">歪</span>{/if}</span>
      </span>
      <span class="shine" style:animation-delay={`${i * 140 + 260}ms`} aria-hidden="true"></span>
    </button>
  {/each}
</div>

<style>
  .reveals { position: fixed; top: 18px; left: 50%; transform: translateX(-50%); z-index: 60; display: grid; gap: 10px; justify-items: center; pointer-events: none; }
  .rv { pointer-events: auto; position: relative; overflow: hidden; display: flex; align-items: center; gap: 14px; text-align: left; white-space: normal;
    padding: 12px 22px 12px 14px; min-width: 300px; max-width: min(520px, 80vw); border-radius: 16px;
    background: linear-gradient(120deg, color-mix(in srgb, var(--gold-fill) 20%, var(--panel)), var(--panel) 70%);
    border: 1px solid color-mix(in srgb, var(--gold-fill) 60%, var(--line)); box-shadow: var(--shadow), 0 0 0 1px color-mix(in srgb, var(--gold-fill) 18%, transparent);
    animation: drop 520ms cubic-bezier(.2, 1.25, .35, 1) both; }
  .rv:hover:not(:disabled) { background: linear-gradient(120deg, color-mix(in srgb, var(--gold-fill) 26%, var(--panel)), var(--panel) 70%); }
  .halo { display: grid; border-radius: 50%; animation: halo 1100ms ease-out both; }
  .tx { display: grid; gap: 1px; min-width: 0; }
  small { color: var(--gold); font-weight: 700; font-size: 12px; letter-spacing: .5px; }
  b { font-size: 19px; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub { font-size: 12px; color: var(--text-dim); }
  .shine { position: absolute; inset: 0; pointer-events: none; opacity: 0;
    background: linear-gradient(105deg, transparent 38%, color-mix(in srgb, var(--gold-fill) 42%, transparent) 50%, transparent 62%); animation: shine 900ms ease-out both; }
  @keyframes drop { from { opacity: 0; transform: translateY(-18px) scale(.94); } }
  @keyframes halo { 0% { box-shadow: 0 0 0 0 color-mix(in srgb, var(--gold-fill) 70%, transparent); } 100% { box-shadow: 0 0 0 22px transparent; } }
  @keyframes shine { 0% { opacity: 1; transform: translateX(-70%); } 100% { opacity: 1; transform: translateX(70%); } }
</style>
