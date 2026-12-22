<script lang="ts" module>
  export interface Bar { value: number; label: string; color: string; dashed?: boolean; title: string }
  export interface RefLine { value: number; text: string; cls: "hard" | "exp" }
</script>

<script lang="ts">
  // 每次出金所用抽數（舊→新），附保底與理論期望參考線。
  // 參考線的文字放在圖右側留出的欄位，不會壓在長條上；兩條線太近時文字上下錯開。
  let { items, max = 0, lines = [], aria = "" }: { items: Bar[]; max?: number; lines?: RefLine[]; aria?: string } = $props();
  let width = $state(0);
  const H = 156, PAD_L = 28, PAD_B = 18, PAD_T = 12, LABEL_H = 13;
  let gutter = $derived(lines.length ? Math.min(96, Math.max(...lines.map((l) => l.text.length)) * 10.5 + 10) : 6);
  let top = $derived(Math.max(max, ...items.map((i) => i.value), ...lines.map((l) => l.value), 10));
  let right = $derived(Math.max(PAD_L + 10, width - gutter));
  let inner = $derived(Math.max(10, right - PAD_L));
  let bw = $derived(items.length ? Math.max(2, Math.min(26, inner / items.length - 3)) : 0);
  let step = $derived(items.length ? inner / items.length : 0);
  const y = (v: number) => PAD_T + (H - PAD_T - PAD_B) * (1 - v / top);
  // 文字的垂直位置：照線的高度排，彼此至少隔一行
  let labels = $derived.by(() => {
    const ls = lines.map((l) => ({ ...l, ly: y(l.value) + 4 })).sort((a, b) => a.ly - b.ly);
    for (let i = 1; i < ls.length; i++) if (ls[i].ly - ls[i - 1].ly < LABEL_H) ls[i].ly = ls[i - 1].ly + LABEL_H;
    const over = ls.length ? ls[ls.length - 1].ly - (H - PAD_B) : 0;
    if (over > 0) for (const l of ls) l.ly -= over;
    return ls;
  });
</script>

<div class="wrap" bind:clientWidth={width}>
  {#if width > 0}
    <svg {width} height={H} role="img" aria-label={aria}>
      {#each [0, 0.5, 1] as f (f)}
        <line class="grid" x1={PAD_L} x2={right} y1={y(top * f)} y2={y(top * f)} />
        <text class="ax" x={PAD_L - 4} y={y(top * f) + 4}>{Math.round(top * f)}</text>
      {/each}
      {#each items as it, i (i)}
        <rect x={PAD_L + i * step + (step - bw) / 2} y={y(it.value)} width={bw} height={Math.max(1, H - PAD_B - y(it.value))} rx="2" fill={it.color} class={{ dashed: it.dashed }} style:--i={i}>
          <title>{it.title}</title>
        </rect>
      {/each}
      {#each labels as l (l.cls)}
        <line class="ref {l.cls}" x1={PAD_L} x2={right} y1={y(l.value)} y2={y(l.value)} />
        <line class="tick {l.cls}" x1={right} x2={right + 5} y1={y(l.value)} y2={l.ly - 4} />
        <text class="reft {l.cls}" x={right + 8} y={l.ly}>{l.text}</text>
      {/each}
    </svg>
  {/if}
</div>

<style>
  .wrap { width: 100%; min-height: 156px; }
  svg { display: block; overflow: visible; }
  .grid { stroke: var(--line); stroke-width: 1; }
  .ax { font-size: 10px; fill: var(--text-dim); text-anchor: end; }
  rect { animation: grow var(--t-slow) var(--ease) both; animation-delay: calc(min(var(--i), 40) * 14ms); transform-origin: bottom; transform-box: fill-box; }
  rect.dashed { fill-opacity: 0.35; stroke: var(--text-dim); stroke-dasharray: 2 2; }
  .ref { stroke-width: 1.5; stroke-dasharray: 5 4; }
  .tick { stroke-width: 1; }
  .ref.hard, .tick.hard { stroke: var(--danger-fill); } .ref.exp, .tick.exp { stroke: var(--ok-fill); }
  .reft { font-size: 10.5px; text-anchor: start; } .reft.hard { fill: var(--danger); } .reft.exp { fill: var(--ok); }
  @keyframes grow { from { transform: scaleY(0); } }
</style>
