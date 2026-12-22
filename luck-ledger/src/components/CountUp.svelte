<script lang="ts">
  // 數字進場：從 0（或上一個值）跳到新值。動畫關閉或系統要求減少動態時直接顯示結果。
  import { tween } from "../lib/motion";
  let { value, digits = 0, ms = 620, format }: { value: number; digits?: number; ms?: number; format?: (v: number) => string } = $props();
  let shown = $state(0);
  let last = 0;
  $effect(() => {
    const to = value;
    const cancel = tween(last, to, ms, (v) => (shown = v));
    last = to;
    return cancel;
  });
  const fmt = (v: number) => (format ? format(v) : digits ? v.toFixed(digits) : Math.round(v).toLocaleString("zh-TW"));
</script>

{fmt(shown)}
