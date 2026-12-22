// 抽卡統計用的小型 SVG 圖表（無外部相依、離線可用）。
// 動畫一律用 CSS（.gc-grow、.gc-draw、.gc-sweep），html.no-anim 時全部停用。
"use strict";
(function (global) {
  const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  let uid = 0;
  const fmt = (v, d = 0) => (Number.isFinite(v) ? v.toFixed(d) : "—");

  // 取得漂亮的刻度上限
  function niceMax(v) {
    if (!(v > 0)) return 1;
    const p = Math.pow(10, Math.floor(Math.log10(v)));
    for (const m of [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) if (m * p >= v) return m * p;
    return 10 * p;
  }
  // 計數軸：刻度維持整數（上限取 4 的倍數）
  function countMax(v) {
    const m = niceMax(Math.max(1, v));
    return Math.max(4, Math.ceil(m / 4) * 4);
  }
  function ticks(max, n = 4) {
    const out = [];
    for (let i = 0; i <= n; i++) out.push((max / n) * i);
    return out;
  }
  function yAxis(max, x0, x1, y, h, fmtTick) {
    return ticks(max).map((t) => {
      const yy = y + h - (t / max) * h;
      return `<line class="gc-grid" x1="${x0}" x2="${x1}" y1="${yy}" y2="${yy}"/>` +
        `<text class="gc-tick" x="${x0 - 6}" y="${yy + 4}" text-anchor="end">${esc(fmtTick ? fmtTick(t) : Math.round(t))}</text>`;
    }).join("");
  }
  const textW = (t, px = 10) => [...String(t)].reduce((a, c) => a + (c.charCodeAt(0) > 255 ? px : px * 0.64), 0);

  // 參考線標籤放在圖外右側；彼此太近時上下錯開，並用短線連回原本的高度。
  function sideLabels(lines, toY, H, top, bottom) {
    const items = lines.map((l) => ({ ...l, y0: toY(l.value) })).sort((a, b) => a.y0 - b.y0);
    const gap = 24;
    items.forEach((it, i) => { it.y = Math.max(it.y0, i ? items[i - 1].y + gap : top + 10); });
    for (let i = items.length - 1; i >= 0; i--) {
      const lim = i === items.length - 1 ? bottom - 12 : items[i + 1].y - gap;
      if (items[i].y > lim) items[i].y = lim;
    }
    return items.map((it) => `<g class="gc-lbl">` +
      `<path class="gc-ref ${it.cls || ""}" d="M0 ${it.y0} L6 ${it.y0} L10 ${it.y}" fill="none"/>` +
      `<text class="gc-ref-t ${it.cls || ""}" x="13" y="${it.y - 2}">${esc(it.name)}</text>` +
      `<text class="gc-ref-v ${it.cls || ""}" x="13" y="${it.y + 10}">${esc(it.text)}</text></g>`).join("");
  }

  // 每次出金所用抽數（直條），依可用寬度 opts.width 繪製。
  // items: [{value, label, title, color, dashed, img, initial}]
  // opts: {width, max, lines: [{value, name, text, cls}], height}
  // 放不下時整張可橫向捲動（y 軸與參考線標籤固定），預設停在最新（最右）的一端。
  function bars(items, opts = {}) {
    const W = Math.max(240, opts.width || 600), H = opts.height || 220;
    const axisW = 34, padT = 14, padB = 34;
    const lines = (opts.lines || []).filter((l) => l.value > 0);
    const sideW = lines.length ? 66 : 6;
    const avail = W - axisW - sideW;
    const n = Math.max(1, items.length);
    const minSlot = 24, maxSlot = 44;
    const scroll = n * minSlot > avail;
    const slot = scroll ? minSlot : Math.min(maxSlot, avail / n);
    const plotW = scroll ? Math.ceil(n * slot + 4) : avail;
    const ch = H - padT - padB;
    const max = niceMax(Math.max(opts.max || 0, ...items.map((d) => d.value), ...lines.map((l) => l.value)));
    const toY = (v) => padT + ch - (v / max) * ch;
    const clip = "gc-c" + ++uid;
    const bw = Math.max(6, Math.min(30, slot * 0.68));
    let axis = `<svg class="gc gc-axis" width="${axisW}" height="${H}" viewBox="0 0 ${axisW} ${H}" aria-hidden="true">`;
    for (const t of ticks(max)) axis += `<text class="gc-tick" x="${axisW - 6}" y="${toY(t) + 4}" text-anchor="end">${Math.round(t)}</text>`;
    axis += `</svg>`;
    let s = `<svg class="gc" width="${plotW}" height="${H}" viewBox="0 0 ${plotW} ${H}" role="img" aria-label="${esc(opts.aria || "長條圖")}">`;
    s += `<defs><clipPath id="${clip}" clipPathUnits="objectBoundingBox"><circle cx=".5" cy=".5" r=".5"/></clipPath></defs>`;
    for (const t of ticks(max)) s += `<line class="gc-grid" x1="0" x2="${plotW}" y1="${toY(t)}" y2="${toY(t)}"/>`;
    items.forEach((d, i) => {
      const cx = i * slot + slot / 2 + (scroll ? 2 : 0), x = cx - bw / 2, h = (d.value / max) * ch, y = padT + ch - h;
      const delay = Math.min(i * 30, 900);
      s += `<g class="gc-bar"><title>${esc(d.title || d.label + "：" + d.value)}</title>` +
        `<rect class="gc-grow ${d.cls || ""}" style="animation-delay:${delay}ms" x="${x}" y="${y}" width="${bw}" height="${Math.max(h, 1)}" rx="${Math.min(4, bw / 3)}" fill="${d.color || "var(--accent)"}" ${d.dashed ? 'stroke="var(--text)" stroke-dasharray="3 2" fill-opacity=".45"' : ""}/>`;
      if (slot >= 18) s += `<text class="gc-val" x="${cx}" y="${y - 3}" text-anchor="middle">${esc(d.value)}</text>`;
      const cy = H - padB + 18, r = Math.min(12, slot / 2 - 1);
      s += `<circle cx="${cx}" cy="${cy}" r="${r}" class="gc-ava-bg" fill="${d.color || "var(--accent)"}"/>`;
      s += d.img
        ? `<image href="${esc(d.img)}" x="${cx - r}" y="${cy - r}" width="${2 * r}" height="${2 * r}" clip-path="url(#${clip})" preserveAspectRatio="xMidYMid slice"/>`
        : `<text class="gc-ini" x="${cx}" y="${cy + 4}" text-anchor="middle">${esc(d.initial || "?")}</text>`;
      s += `</g>`;
    });
    for (const l of lines) s += `<line class="gc-ref ${l.cls || ""}" x1="0" x2="${plotW}" y1="${toY(l.value)}" y2="${toY(l.value)}"/>`;
    s += `</svg>`;
    const side = `<svg class="gc gc-side" width="${sideW}" height="${H}" viewBox="0 0 ${sideW} ${H}" aria-hidden="true">${sideLabels(lines, toY, H, padT, padT + ch)}</svg>`;
    const hint = scroll ? `<div class="gc-hint">◀ 共 ${items.length} 筆，放不下時可左右捲動；目前顯示最新的一端</div>` : "";
    return `<div class="gc-bars"><div class="gc-axis-col">${axis}</div><div class="gc-scrollwrap"><div class="gc-scroll${scroll ? " on" : ""}">${s}</div></div>${side}</div>${hint}`;
  }

  // 抽數分布：直方圖 + 理論曲線，一律縮放到可用寬度。bins: [{lo, hi, count, expect}]
  function histogram(bins, opts = {}) {
    const W = Math.max(240, opts.width || 480), H = opts.height || 200, padL = 34, padR = 8, padT = 14, padB = 30;
    const ch = H - padT - padB, bw = (W - padL - padR) / bins.length;
    const max = countMax(Math.max(...bins.map((b) => Math.max(b.count, b.expect || 0))));
    const full = bins.map((b) => `${b.lo}-${b.hi}`), short = bins.map((b) => `≤${b.hi}`);
    const fitFull = Math.max(...full.map((t) => textW(t))) + 6 <= bw;
    const labels = fitFull ? full : short;
    const lw = Math.max(...labels.map((t) => textW(t))) + 4;
    const every = Math.max(1, Math.ceil(lw / bw));
    const capH = fitFull ? 0 : 14; // 簡寫標籤時在下方加一行說明
    let s = `<svg class="gc" viewBox="0 0 ${W} ${H + capH}" width="${W}" height="${H + capH}" role="img" aria-label="抽數分布">`;
    s += yAxis(max, padL, W - padR, padT, ch);
    const pts = [];
    bins.forEach((b, i) => {
      const x = padL + i * bw, h = (b.count / max) * ch;
      s += `<g><title>${esc(full[i])} 抽：你 ${b.count} 次${b.expect != null ? `，理論 ${fmt(b.expect, 1)} 次` : ""}</title>` +
        `<rect class="gc-grow" style="animation-delay:${i * 40}ms" x="${x + bw * 0.12}" y="${padT + ch - h}" width="${bw * 0.76}" height="${Math.max(h, 0.5)}" rx="3" fill="${opts.color || "var(--accent)"}"/></g>`;
      if ((bins.length - 1 - i) % every === 0) s += `<text class="gc-tick" x="${x + bw / 2}" y="${H - 12}" text-anchor="middle">${esc(labels[i])}</text>`;
      if (b.expect != null) pts.push([x + bw / 2, padT + ch - (b.expect / max) * ch]);
    });
    if (!fitFull) s += `<text class="gc-tick" x="${W - padR}" y="${H + capH - 2}" text-anchor="end">每格 ${bins[0].hi - bins[0].lo + 1} 抽，標示上限</text>`;
    if (pts.length > 1) {
      const d = pts.map((p, i) => (i ? "L" : "M") + p[0].toFixed(1) + " " + p[1].toFixed(1)).join(" ");
      s += `<path class="gc-draw gc-theory" pathLength="1" d="${d}"/>`;
      s += pts.map((p) => `<circle class="gc-dot" cx="${p[0]}" cy="${p[1]}" r="3"/>`).join("");
    }
    return s + "</svg>";
  }

  // 堆疊直條（趨勢），一律縮放到可用寬度；最新一格一定有標籤。
  // buckets: [{key, parts: [value…]}]，series: [{label, color}]
  function stacked(buckets, series, opts = {}) {
    const W = Math.max(240, opts.width || 600), H = opts.height || 220, padL = 40, padR = 8, padT = 12, padB = 30;
    const n = Math.max(1, buckets.length), ch = H - padT - padB;
    const slot = Math.min(80, (W - padL - padR) / n);
    const bw = Math.max(1, slot * 0.78), gap = slot - bw;
    const max = countMax(Math.max(...buckets.map((b) => b.parts.reduce((a, c) => a + c, 0))));
    const lab = (k) => (opts.short ? opts.short(k) : k);
    const lw = Math.max(...buckets.map((b) => textW(lab(b.key)))) + 8;
    const every = Math.max(1, Math.ceil(lw / slot));
    let s = `<svg class="gc" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" role="img" aria-label="${esc(opts.aria || "趨勢")}">`;
    s += yAxis(max, padL, W - padR, padT, ch);
    buckets.forEach((b, i) => {
      const x = padL + i * slot + gap / 2;
      let y = padT + ch;
      const total = b.parts.reduce((a, c) => a + c, 0);
      const tip = `${b.key}：共 ${total} 抽` + series.map((sr, k) => (b.parts[k] ? `，${sr.label} ${b.parts[k]}` : "")).join("");
      s += `<g class="gc-col" style="animation-delay:${Math.min(i * 15, 900)}ms"><title>${esc(tip)}</title>`;
      s += `<rect x="${x - gap / 2}" y="${padT}" width="${slot}" height="${ch}" fill="transparent"/>`;
      b.parts.forEach((v, k) => {
        if (!v) return;
        const h = (v / max) * ch;
        y -= h;
        s += `<rect x="${x}" y="${y}" width="${bw}" height="${h}" fill="${series[k].color}"/>`;
      });
      s += `</g>`;
    });
    // 標籤從最新往回放，彼此不重疊、不超出圖面。
    let left = Infinity;
    for (let i = n - 1; i >= 0; i -= every) {
      const t = lab(buckets[i].key), w = textW(t) + 2;
      const cx = Math.min(Math.max(padL + i * slot + slot / 2, padL - 6 + w / 2), W - w / 2);
      if (cx + w / 2 > left - 8 || cx - w / 2 < padL - 8) continue;
      s += `<text class="gc-tick" x="${cx}" y="${H - 12}" text-anchor="middle">${esc(t)}</text>`;
      left = cx - w / 2;
    }
    return s + "</svg>";
  }

  // 環形圖。parts: [{label, value, color}]
  function donut(parts, opts = {}) {
    const total = parts.reduce((a, p) => a + p.value, 0);
    const R = 52, C = 2 * Math.PI * R, size = 140;
    let off = 0, s = `<svg class="gc gc-donut" viewBox="0 0 ${size} ${size}" width="${size}" height="${size}" role="img" aria-label="${esc(opts.aria || "比例")}">`;
    s += `<circle cx="70" cy="70" r="${R}" class="gc-track"/>`;
    parts.forEach((p, i) => {
      if (!p.value || !total) return;
      const len = (p.value / total) * C;
      s += `<circle class="gc-sweep" style="--len:${len.toFixed(2)};--c:${C.toFixed(2)};animation-delay:${i * 120}ms" cx="70" cy="70" r="${R}" fill="none" stroke="${p.color}" stroke-width="18"` +
        ` stroke-dasharray="${len.toFixed(2)} ${(C - len).toFixed(2)}" stroke-dashoffset="${(-off).toFixed(2)}" transform="rotate(-90 70 70)"><title>${esc(p.label)}：${p.value}（${fmt((p.value / total) * 100, 1)}%）</title></circle>`;
      off += len;
    });
    s += `<text x="70" y="66" text-anchor="middle" class="gc-center">${esc(opts.center ?? total)}</text>`;
    s += `<text x="70" y="86" text-anchor="middle" class="gc-center-s">${esc(opts.sub || "")}</text></svg>`;
    const legend = parts.filter((p) => p.value).map((p) =>
      `<li><i style="background:${p.color}"></i>${esc(p.label)}<b>${p.value}</b><em>${total ? fmt((p.value / total) * 100, 1) + "%" : ""}</em></li>`).join("");
    return `<div class="gc-donut-wrap">${s}<ul class="gc-legend">${legend}</ul></div>`;
  }

  // 半圓保底進度。soft 為開始遞增的抽數（可省略）。
  function gauge(value, max, opts = {}) {
    const ratio = max > 0 ? Math.min(1, value / max) : 0;
    const R = 54, L = Math.PI * R;
    const color = opts.color || (ratio >= 0.85 ? "var(--danger)" : ratio >= 0.6 ? "var(--r6)" : "var(--ok)");
    let s = `<svg class="gc gc-gauge" viewBox="0 0 140 84" width="140" height="84" role="img" aria-label="保底進度 ${value}/${max}">`;
    s += `<path d="M16 74 A${R} ${R} 0 0 1 124 74" class="gc-track" fill="none" stroke-width="12" stroke-linecap="round"/>`;
    s += `<path class="gc-sweep" style="--len:${(ratio * L).toFixed(2)};--c:${L.toFixed(2)}" d="M16 74 A${R} ${R} 0 0 1 124 74" fill="none" stroke="${color}" stroke-width="12" stroke-linecap="round" stroke-dasharray="${(ratio * L).toFixed(2)} ${L.toFixed(2)}"/>`;
    if (opts.soft > 0 && opts.soft < max) {
      const a = Math.PI * (1 - opts.soft / max), x = 70 + R * Math.cos(a), y = 74 - R * Math.sin(a);
      s += `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="3" class="gc-soft"><title>第 ${opts.soft} 抽起機率提升</title></circle>`;
    }
    s += `<text x="70" y="62" text-anchor="middle" class="gc-center">${esc(value)}</text>`;
    s += `<text x="70" y="80" text-anchor="middle" class="gc-center-s">/ ${esc(max)} 抽</text></svg>`;
    return s;
  }

  // 百分位條：0 非、100 歐，標出自己的位置。
  function luckBar(luck, gradeKey) {
    const v = Math.max(0, Math.min(100, luck));
    return `<div class="gc-luck" role="img" aria-label="運氣百分位 ${fmt(v, 0)}">
      <div class="gc-luck-track"><i class="gc-luck-mark ${esc(gradeKey || "")}" style="--x:${v}%"></i></div>
      <div class="gc-luck-scale"><span>非酋</span><span>平均</span><span>歐皇</span></div></div>`;
  }

  // 捲動區：預設捲到最右（最新），並依位置顯示左右的淡出提示。
  function initScroll(root) {
    (root || document).querySelectorAll(".gc-scroll.on").forEach((el) => {
      const wrap = el.parentElement;
      const upd = () => {
        wrap.classList.toggle("more-left", el.scrollLeft > 2);
        wrap.classList.toggle("more-right", el.scrollLeft + el.clientWidth < el.scrollWidth - 2);
      };
      el.scrollLeft = el.scrollWidth;
      upd();
      el.addEventListener("scroll", upd, { passive: true });
    });
  }

  global.GC = { bars, histogram, stacked, donut, gauge, luckBar, niceMax, initScroll };
})(window);
