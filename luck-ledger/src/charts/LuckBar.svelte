<script lang="ts">
  // 運氣百分位：0（最非）到 100（最歐）。
  let { luck, grade, compact = false }: { luck: number; grade: string; compact?: boolean } = $props();
  let at = $state(50);
  $effect(() => {
    const v = Math.min(100, Math.max(0, luck));
    const id = requestAnimationFrame(() => (at = v));
    return () => cancelAnimationFrame(id);
  });
</script>

<div class={["luck", { compact }]} role="img" aria-label={`運氣百分位 ${luck.toFixed(0)}（0 最非、100 最歐）`}>
  <div class="rail"></div>
  <div class="mark {grade}" style:left={`${at}%`}></div>
  {#if !compact}<div class="ends"><span>非</span><span>中位</span><span>歐</span></div>{/if}
</div>

<style>
  .luck { position: relative; height: 30px; margin: 8px 2px 2px; }
  .luck.compact { height: 8px; margin: 0; }
  .rail { height: 8px; border-radius: 4px; background: linear-gradient(90deg, var(--danger-fill), var(--warn) 35%, var(--text-faint) 50%, var(--ok-fill) 70%, var(--accent)); opacity: 0.9; }
  .compact .rail { height: 6px; margin-top: 1px; }
  .mark { position: absolute; top: -4px; width: 4px; height: 16px; border-radius: 2px; background: var(--text); transform: translateX(-2px); box-shadow: 0 0 0 2px var(--panel); transition: left var(--t-slow) var(--ease); }
  .compact .mark { top: -3px; height: 14px; }
  .ends { display: flex; justify-content: space-between; font-size: 11px; color: var(--text-dim); margin-top: 4px; }
</style>
