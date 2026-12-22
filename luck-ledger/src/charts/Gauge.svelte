<script lang="ts">
  // 保底進度環：目前墊抽 / 上限，軟保底起點以刻度標示。進場時從 0 掃到目前位置，數字同步跳動。
  import CountUp from "../components/CountUp.svelte";
  let { value, max, soft = 0, label = "", size = 104 }: { value: number; max: number; soft?: number; label?: string; size?: number } = $props();
  const R = 44;
  const C = 2 * Math.PI * R;
  let ratio = $derived(max > 0 ? Math.min(1, Math.max(0, value / max)) : 0);
  let level = $derived(soft && value >= soft ? "hot" : ratio >= 0.6 ? "warm" : "cool");
  let softAngle = $derived(soft && max ? (soft / max) * 360 : 0);
  let drawn = $state(false);
  $effect(() => {
    const id = requestAnimationFrame(() => (drawn = true));
    return () => cancelAnimationFrame(id);
  });
</script>

<div class="gauge {level}" style:width={`${size}px`} style:height={`${size}px`} role="img" aria-label={`${label}保底進度 ${value} / ${max}`}>
  <svg viewBox="0 0 110 110" aria-hidden="true">
    <circle class="track" cx="55" cy="55" r={R} />
    <circle class="bar" cx="55" cy="55" r={R} stroke-dasharray={`${C * (drawn ? ratio : 0)} ${C}`} transform="rotate(-90 55 55)" />
    {#if soft}
      <line class="soft" x1="55" y1="4" x2="55" y2="17" transform={`rotate(${softAngle} 55 55)`} />
    {/if}
  </svg>
  <div class="txt"><b class="num"><CountUp {value} /></b><span class="num">/ {max}</span></div>
</div>

<style>
  .gauge { position: relative; flex: none; }
  svg { width: 100%; height: 100%; display: block; }
  .track { fill: none; stroke: var(--line); stroke-width: 9; }
  .bar { fill: none; stroke: var(--accent); stroke-width: 9; stroke-linecap: round; transition: stroke-dasharray var(--t-slow) var(--ease); }
  .warm .bar { stroke: var(--warn); }
  .hot .bar { stroke: var(--danger-fill); }
  .soft { stroke: var(--text-dim); stroke-width: 2; }
  .txt { position: absolute; inset: 0; display: grid; place-content: center; text-align: center; line-height: 1.1; }
  .txt b { font-size: 26px; font-weight: 700; }
  .txt span { font-size: 12px; color: var(--text-dim); }
</style>
