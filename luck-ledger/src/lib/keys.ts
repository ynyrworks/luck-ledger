// 全域鍵盤操作：
//   Alt+0 總覽、Alt+1..9 切換側欄上的遊戲、Ctrl+1..3 切換分頁、F5 更新（總覽是全部更新）、
//   Ctrl+F 搜尋紀錄、Ctrl+E 匯出 CSV、Ctrl+, 設定、Esc 關閉對話框。
// 同時擋下 WebView 的重新整理、列印等瀏覽器快捷鍵。
import { app, go, shownGames } from "./state.svelte";

export const actions = { sync: () => {}, exportCsv: () => {} } as { sync: () => void; exportCsv: () => void };

function focusSearch(tries = 20) {
  const el = document.getElementById("rec-search") as HTMLInputElement | null;
  if (el) {
    el.focus();
    el.select();
  } else if (tries > 0) setTimeout(() => focusSearch(tries - 1), 60);
}

export function keys(e: KeyboardEvent) {
  const k = e.key;
  const inField = (e.target as HTMLElement | null)?.closest?.("input, textarea, select");
  if (e.ctrlKey && (k === "f" || k === "F")) {
    // 瀏覽器的尋找列不適用；改成搜尋紀錄（不在遊戲頁時不做事）
    e.preventDefault();
    if (app.route.page === "game") {
      if (app.route.tab !== "records") go(`#/g/${app.route.game}/records`);
      focusSearch();
    }
    return;
  }
  if ((e.ctrlKey && ["r", "R", "p", "P", "g", "G", "j", "J", "u", "U"].includes(k)) || (e.ctrlKey && e.shiftKey && ["i", "I"].includes(k)) || k === "F3" || k === "F7" || k === "BrowserRefresh") {
    e.preventDefault();
    return;
  }
  if (k === "F5") {
    e.preventDefault();
    actions.sync();
    return;
  }
  if (e.altKey && !e.ctrlKey && /^[0-9]$/.test(k)) {
    e.preventDefault();
    const g = shownGames()[Number(k) - 1];
    if (k === "0") go("#/");
    else if (g) go(`#/g/${g}/${app.route.page === "game" ? app.route.tab : "stats"}`);
    return;
  }
  if (e.ctrlKey && !e.altKey && /^[1-3]$/.test(k) && app.route.page === "game") {
    e.preventDefault();
    go(`#/g/${app.route.game}/${["stats", "records", "data"][Number(k) - 1]}`);
    return;
  }
  if (e.ctrlKey && (k === "e" || k === "E") && !inField) {
    e.preventDefault();
    actions.exportCsv();
    return;
  }
  if (e.ctrlKey && k === ",") {
    e.preventDefault();
    go("#/settings");
  }
}
