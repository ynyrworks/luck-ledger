<script lang="ts" module>
  export interface Part { label: string; value: number; color: string }
</script>

<script lang="ts">
  let { parts, center = "", sub = "", aria = "", size = 120, legend = true }: { parts: Part[]; center?: string | number; sub?: string; aria?: string; size?: number; legend?: boolean } = $props();
  const R = 40;
  const C = 2 * Math.PI * R;
  let total = $derived(parts.reduce((a, p) => a + p.value, 0));
  let drawn = $state(false);
  $effect(() => {
    const id = requestAnimationFrame(() => (drawn = true));
    return () => cancelAnimationFrame(id);
  });
  let segs = $derived.by(() => {
    let acc = 0;
    return parts.map((p) => {
      const len = total > 0 ? (p.value / total) * C : 0;
      const s = { ...p, len, off: -acc };
      acc += len;
      return s;
    });
  });
</script>

<div class="donut">
  <svg viewBox="0 0 100 100" width={size} height={size} role="img" aria-label={aria}>
    <circle cx="50" cy="50" r={R} class="track" />
    <g class={{ sweep: true, drawn }}>
      {#each segs as s (s.label)}
        {#if s.len > 0}
          <circle cx="50" cy="50" r={R} class="seg" stroke={s.color} stroke-dasharray={`${s.len} ${C}`} stroke-dashoffset={s.off} transform="rotate(-90 50 50)">
            <title>{s.label}：{s.value}</title>
          </circle>
        {/if}
      {/each}
    </g>
    <text x="50" y="50" class="c">{center}</text>
    <text x="50" y="64" class="s">{sub}</text>
  </svg>
  {#if legend}
    <ul class="keys">
      {#each parts as p (p.label)}
        <li><i style:background={p.color}></i>{p.label}<b>{p.value.toLocaleString("zh-TW")}</b></li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .donut { display: flex; gap: 14px; align-items: center; }
  svg { flex: none; }
  .track { fill: none; stroke: var(--line); stroke-width: 12; }
  .seg { fill: none; stroke-width: 12; }
  .sweep { opacity: 0; transform: rotate(-70deg) scale(.92); transform-origin: 50px 50px; transition: opacity var(--t-slow) ease, transform var(--t-slow) var(--ease); }
  .sweep.drawn { opacity: 1; transform: none; }
  .c { font-size: 15px; font-weight: 700; text-anchor: middle; fill: var(--text); }
  .s { font-size: 8px; text-anchor: middle; fill: var(--text-dim); }
  .keys { list-style: none; margin: 0; padding: 0; font-size: 12px; display: grid; gap: 4px; }
  .keys li { display: flex; align-items: center; gap: 6px; color: var(--text-dim); white-space: nowrap; }
  .keys b { color: var(--text); font-weight: 600; margin-left: auto; padding-left: 10px; font-variant-numeric: tabular-nums; }
  i { width: 9px; height: 9px; border-radius: 3px; display: inline-block; }
</style>
