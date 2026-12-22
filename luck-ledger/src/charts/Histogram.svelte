<script lang="ts" module>
  export interface Bin { lo: number; hi: number; count: number; expect: number | null }
</script>

<script lang="ts">
  // 出金抽數分布（每 10 抽一格），綠線為官方機率推得的理論次數。
  let { bins, aria = "" }: { bins: Bin[]; aria?: string } = $props();
  let width = $state(0);
  const H = 140, PAD_B = 18, PAD_T = 8, PAD_L = 22;
  let top = $derived(Math.max(1, ...bins.map((b) => Math.max(b.count, b.expect ?? 0))));
  let step = $derived(bins.length ? (width - PAD_L - 4) / bins.length : 0);
  const y = (v: number) => PAD_T + (H - PAD_T - PAD_B) * (1 - v / top);
  let path = $derived(bins.some((b) => b.expect !== null) ? bins.map((b, i) => `${i ? "L" : "M"}${PAD_L + i * step + step / 2},${y(b.expect ?? 0)}`).join(" ") : "");
  let every = $derived(Math.max(1, Math.ceil(bins.length / Math.max(1, Math.floor(width / 42)))));
</script>

<div class="wrap" bind:clientWidth={width}>
  {#if width > 0}
    <svg {width} height={H} role="img" aria-label={aria}>
      <line class="base" x1={PAD_L} x2={width - 4} y1={H - PAD_B} y2={H - PAD_B} />
      <text class="ax" x={PAD_L - 4} y={y(top) + 4}>{Math.round(top)}</text>
      {#each bins as b, i (b.lo)}
        <rect x={PAD_L + i * step + 2} y={y(b.count)} width={Math.max(1, step - 4)} height={H - PAD_B - y(b.count)} rx="2" style:--i={i}>
          <title>{b.lo}–{b.hi} 抽：{b.count} 次{b.expect !== null ? `（理論 ${b.expect.toFixed(1)}）` : ""}</title>
        </rect>
        {#if i % every === 0}<text class="lab" x={PAD_L + i * step + step / 2} y={H - 4}>{b.lo}</text>{/if}
      {/each}
      {#if path}
        <path class="theory" d={path} pathLength="1" />
      {/if}
    </svg>
  {/if}
</div>

<style>
  .wrap { width: 100%; min-height: 140px; }
  svg { display: block; }
  rect { fill: color-mix(in srgb, var(--gold-fill) 78%, transparent); animation: grow var(--t-slow) var(--ease) both; animation-delay: calc(var(--i) * 30ms); transform-origin: bottom; transform-box: fill-box; }
  .base { stroke: var(--line); }
  .ax { font-size: 10px; fill: var(--text-dim); text-anchor: end; }
  .lab { font-size: 10px; fill: var(--text-dim); text-anchor: middle; }
  .theory { fill: none; stroke: var(--ok-fill); stroke-width: 2; stroke-dasharray: 1; animation: draw calc(var(--t-slow) * 1.4) ease both; animation-delay: 160ms; }
  @keyframes grow { from { transform: scaleY(0); } }
  @keyframes draw { from { stroke-dashoffset: 1; } to { stroke-dashoffset: 0; } }
</style>
