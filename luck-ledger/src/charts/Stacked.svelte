<script lang="ts" module>
  export interface Series { label: string; color: string }
</script>

<script lang="ts">
  // 抽卡趨勢：每月或每日的各星級抽數堆疊。
  let { buckets, series, short = (k: string) => k, aria = "" }: { buckets: { key: string; parts: number[] }[]; series: Series[]; short?: (k: string) => string; aria?: string } = $props();
  let width = $state(0);
  const H = 170, PAD_B = 20, PAD_T = 8, PAD_L = 30;
  let top = $derived(Math.max(1, ...buckets.map((b) => b.parts.reduce((a, x) => a + x, 0))));
  let step = $derived(buckets.length ? (width - PAD_L - 4) / buckets.length : 0);
  // 柱子最寬 64px，置中於自己的格子（只有一兩個月時不會撐滿整列）
  let barW = $derived(Math.min(64, Math.max(1, step - Math.min(4, step * 0.3))));
  const y = (v: number) => PAD_T + (H - PAD_T - PAD_B) * (1 - v / top);
  let every = $derived(Math.max(1, Math.ceil(buckets.length / Math.max(1, Math.floor(width / 56)))));
  function stack(parts: number[]) {
    let acc = 0;
    return parts.map((v) => {
      const s = { y0: acc, y1: acc + v };
      acc += v;
      return s;
    });
  }
</script>

<div class="wrap" bind:clientWidth={width}>
  {#if width > 0}
    <svg {width} height={H} role="img" aria-label={aria}>
      {#each [0.5, 1] as f (f)}
        <line class="grid" x1={PAD_L} x2={width - 4} y1={y(top * f)} y2={y(top * f)} />
        <text class="ax" x={PAD_L - 4} y={y(top * f) + 4}>{Math.round(top * f)}</text>
      {/each}
      {#each buckets as b, i (b.key)}
        <g class="col" style:--i={i}>
          <title>{b.key}：{b.parts.map((v, j) => `${series[j].label} ${v}`).join("、")}</title>
          {#each stack(b.parts) as s, j (j)}
            {#if s.y1 > s.y0}
              <rect x={PAD_L + i * step + (step - barW) / 2} width={barW} y={y(s.y1)} height={y(s.y0) - y(s.y1)} fill={series[j].color} />
            {/if}
          {/each}
          {#if i % every === 0}<text class="lab" x={PAD_L + i * step + step / 2} y={H - 5}>{short(b.key)}</text>{/if}
        </g>
      {/each}
      <line class="grid" x1={PAD_L} x2={width - 4} y1={H - PAD_B} y2={H - PAD_B} />
    </svg>
    <div class="keys">
      {#each series as s (s.label)}<span><i style:background={s.color}></i>{s.label}</span>{/each}
    </div>
  {/if}
</div>

<style>
  .wrap { width: 100%; min-height: 190px; }
  svg { display: block; }
  .grid { stroke: var(--line); }
  .col rect { animation: grow var(--t-slow) var(--ease) both; animation-delay: calc(min(var(--i), 30) * 16ms); transform-origin: 0 150px; }
  @keyframes grow { from { transform: scaleY(0); } }
  .ax { font-size: 10px; fill: var(--text-dim); text-anchor: end; }
  .lab { font-size: 10px; fill: var(--text-dim); text-anchor: middle; }
  .keys { display: flex; gap: 14px; font-size: 12px; color: var(--text-dim); margin-top: 4px; }
  i { display: inline-block; width: 9px; height: 9px; border-radius: 3px; margin-right: 5px; }
</style>
