<script lang="ts">
  // 物品頭像：有快取圖片就顯示圖片；沒有時用名稱首字（圖片引導完成前的替代樣式）。
  import { displayName, iconSrc } from "../lib/state.svelte";
  import { initial } from "../lib/format";
  let { game, itemId = "", name, tier = 3, size = 34, ring = true }: { game: string; itemId?: string; name: string; tier?: number; size?: number; ring?: boolean } = $props();
  let src = $derived(iconSrc(game, itemId, name));
  let failed = $state(false);
  let loaded = $state(false);
  $effect(() => {
    void src;
    failed = false;
    loaded = false;
  });
</script>

<span class={["ava", `t${tier}`, { ring, img: !!src && !failed }]} style:width={`${size}px`} style:height={`${size}px`} style:font-size={`${Math.round(size * 0.42)}px`} aria-hidden="true">
  {#if src && !failed}
    <img {src} alt="" class={{ in: loaded }} onload={() => (loaded = true)} onerror={() => (failed = true)} draggable="false" />
  {:else}
    {initial(displayName(game, itemId, name))}
  {/if}
</span>

<style>
  .ava { display: inline-grid; place-items: center; border-radius: 50%; flex: none; overflow: hidden; font-weight: 700; position: relative;
    background: color-mix(in srgb, var(--rc) 20%, var(--panel2)); color: var(--rc); }
  .ava.ring { box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--rf) 85%, transparent); }
  .ava.img { background: radial-gradient(circle at 50% 30%, color-mix(in srgb, var(--rf) 38%, var(--panel3)), var(--panel3)); }
  .t3 { --rc: var(--gold); --rf: var(--gold-fill); } .t2 { --rc: var(--purple); --rf: var(--purple-fill); }
  .t1 { --rc: var(--blue); --rf: var(--blue-fill); } .t0 { --rc: var(--text-dim); --rf: var(--line-strong); }
  img { width: 100%; height: 100%; object-fit: cover; opacity: 0; transition: opacity var(--t-mid) ease; border-radius: 50%; padding: 2px; }
  img.in { opacity: 1; }
</style>
