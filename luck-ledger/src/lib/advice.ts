// 把錯誤訊息翻成「下一步可以做什麼」，以及判斷紀錄是不是該更新了（純函式，有單元測試）。

export const isOffline = (err: string) => /無法連線|連不上|沒有網路|請求 .* 失敗|timed? ?out|逾時|dns|connect/i.test(err);
export const isCancelled = (err: string) => /已取消/.test(err);

export type AdviceCtx = { kind: string; game?: string };

/** 失敗後的下一步。回傳一句白話；不重複錯誤原文。 */
export function nextStep(err: string, ctx: AdviceCtx): string {
  if (!err) return "";
  if (isCancelled(err)) return ctx.kind === "icons" ? "已下載的圖片都留著，再按一次會從沒抓到的接著抓。" : "已寫入的紀錄都留著，再按一次會接著更新。";
  if (isOffline(err)) {
    if (ctx.kind === "icons") return "紀錄與統計不受影響。連上網路後再按一次，或改用「從資料夾匯入」。";
    return `紀錄都在這台電腦，統計照常可看。連上網路後再按一次${ctx.game === "silverpalace" ? "一鍵讀取" : "更新"}。`;
  }
  if (/429|限流|過於頻繁|頻繁/.test(err)) return "官方暫時限制了讀取頻率。等幾分鐘再試，不要連續重按。";
  if (/過期|失效|expired|40100|重新登|沒有保存帳號 token|缺少 token/i.test(err)) {
    if (ctx.game === "silverpalace") return "授權已過期。回遊戲重新開一次破幕紀錄頁，再按一鍵讀取。";
    if (ctx.game === "endfield" || ctx.game === "arknights") return "登入已過期。到「更新與匯入」重新加入帳號就能繼續。";
    if (ctx.game === "arknights_yostar") return "Yostar 登入已失效。到「更新與匯入」按「登入」，在帳號中心視窗重新登入一次就能繼續。";
    if (ctx.game === "wuwa") return "紀錄網址已過期。在遊戲裡重新開一次「喚取紀錄」頁，再回來按更新。";
    return "授權已過期。在遊戲內重新開一次抽卡紀錄頁，再回來按更新。";
  }
  if (ctx.game === "wuwa" && /找不到|記錄檔|Client\.log/.test(err)) {
    return "先在遊戲裡開一次「喚取紀錄」頁再回來按更新；還是找不到的話，到「更新與匯入」指定遊戲資料夾，或直接貼上紀錄網址。";
  }
  if (/找不到抽卡紀錄網址|沒有回傳紀錄|webCaches|Player\.log|output_log|找不到遊戲/.test(err)) {
    return "先在遊戲裡開一次「抽卡紀錄」頁再回來按更新；還是找不到的話，到「更新與匯入」指定遊戲資料夾。";
  }
  if (/正在使用|無法讀取快取檔/.test(err)) return "遊戲正在使用這些檔案。先關閉遊戲，再按一次更新。";
  if (/正在進行中/.test(err)) return "同樣的工作還在跑，等它結束就好。";
  if (/HTTP 5\d\d|伺服器回應錯誤|回應格式錯誤/.test(err)) return "官方伺服器暫時有狀況，晚一點再試。已有的紀錄不受影響。";
  if (/沒有可用的圖片快取/.test(err)) return "請選舊版程式的 cache\\icons 資料夾，或改用下載。";
  if (ctx.game === "silverpalace") return "可以再試一次；若一直失敗，展開下面的「其他方式」改用手動貼上或匯入備份。";
  return ctx.kind === "icons" ? "可以再試一次；圖片只是輔助，沒有也能用。" : "可以再試一次；若一直失敗，到「更新與匯入」換一種取得方式。";
}

/** 紀錄時間字串轉毫秒：純數字是時間戳（秒或毫秒），其餘當本機時間的「YYYY-MM-DD HH:MM:SS」。無法解析回傳 0。 */
export function tsToMs(ts: string | number | undefined | null): number {
  if (ts === undefined || ts === null || ts === "") return 0;
  const s = String(ts).trim();
  if (/^\d{9,}$/.test(s)) {
    const n = Number(s);
    return n < 1e12 ? n * 1000 : n;
  }
  const m = s.match(/^(\d{4})[-/](\d{1,2})[-/](\d{1,2})(?:[T ](\d{1,2}):(\d{2})(?::(\d{2}))?)?/);
  if (!m) return 0;
  return new Date(+m[1], +m[2] - 1, +m[3], +(m[4] ?? 0), +(m[5] ?? 0), +(m[6] ?? 0)).getTime();
}

export type Freshness = { level: "fresh" | "ok" | "stale" | "never"; days: number; text: string };

/** 多久沒更新：以上次更新時間為準，沒有就用最新一筆紀錄的時間。超過 7 天提醒該更新了。 */
export function freshness(lastSync: string, latestMs: number, now: number): Freshness {
  const synced = tsToMs(lastSync);
  const ref = synced || latestMs;
  if (!ref) return { level: "never", days: -1, text: "還沒有更新過" };
  const days = Math.max(0, Math.floor((now - ref) / 864e5));
  const when = days === 0 ? "今天" : days === 1 ? "昨天" : `${days} 天前`;
  const text = synced ? `${when}更新` : `最新紀錄在${when}`;
  return { level: days >= 7 ? "stale" : days >= 2 ? "ok" : "fresh", days, text };
}

/** 幾天前（給最近出金用）。 */
export function ago(ms: number, now: number): string {
  if (!ms) return "";
  const days = Math.floor((now - ms) / 864e5);
  if (days <= 0) return "今天";
  if (days === 1) return "昨天";
  if (days < 30) return `${days} 天前`;
  if (days < 365) return `${Math.floor(days / 30)} 個月前`;
  return `${Math.floor(days / 365)} 年前`;
}

/** 這款遊戲能不能從程式裡直接發動更新。白銀之城一律要使用者自己到該頁按，不可自動。 */
export function updatePlan(game: string, canSync: boolean, acc: { hasToken: boolean } | undefined): { auto: boolean; reason: string } {
  if (game === "silverpalace") return { auto: false, reason: "要自己到白銀之城頁按「一鍵讀取」" };
  if (!acc) return { auto: false, reason: "還沒有帳號" };
  if (!canSync) return { auto: false, reason: "只能匯入檔案，不支援直接更新" };
  if ((game === "endfield" || game === "arknights") && !acc.hasToken) return { auto: false, reason: "沒有保存登入，要重新加入帳號" };
  if (game === "arknights_yostar" && !acc.hasToken) return { auto: false, reason: "沒有保存登入，要在帳號中心視窗重新登入" };
  return { auto: true, reason: "" };
}
