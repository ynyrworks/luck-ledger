function loadPlaywright() {
  try { return require("playwright-core"); } catch {}
  if (process.env.PLAYWRIGHT_PACKAGE) return require(process.env.PLAYWRIGHT_PACKAGE);
  throw new Error("playwright-core not found");
}
async function launchHeadless(chromium) {
  for (const opts of [{headless: true}, {channel: "chrome", headless: true}, {channel: "msedge", headless: true}]) {
    try { return await chromium.launch(opts); } catch {}
  }
  throw new Error("no headless Chromium/Chrome/Edge available");
}
const {chromium} = loadPlaywright();
const {randomBytes} = require("node:crypto");
let step = "啟動";
(async () => {
  const browser = await launchHeadless(chromium);
  try {
    const p = await browser.newPage();
    p.setDefaultTimeout(5000);
    await p.goto(process.argv[2]);
    const paste = (value) => p.evaluate(v => {
      const data = new DataTransfer();
      data.setData("text/plain", v);
      document.querySelector("#silverPaste").dispatchEvent(new ClipboardEvent("paste", {clipboardData: data, cancelable: true}));
    }, value);

    step = "預設先設紀錄篩選";
    await p.click("[data-game=silverpalace]");
    await p.click("[data-tab=records]");
    await p.selectOption("#recKind", "weapon");
    await p.selectOption("#recRarity", "5");

    step = "全部卡池貼上（含空池、過期與首演兩頁）";
    await p.click("[data-tab=accounts]");
    await p.selectOption("#silverDirectPool", "");
    const tok = randomBytes(16).toString("hex");
    await paste("123|976|2001:empty-token|1001:expired-token|4001:" + tok);
    await p.waitForSelector("#silverDirectMsg.status");
    const firstMsg = await p.innerText("#silverDirectMsg");
    if (!firstMsg.includes("代碼 -7399") || !firstMsg.includes("官方回傳空清單") || !firstMsg.includes("新增 2 筆") || !firstMsg.includes("已選取匯入帳號") || firstMsg.includes(tok)) {
      throw Error("firstMsg=" + firstMsg);
    }

    step = "統計顯示首演兩抽";
    await p.click("[data-tab=stats]");
    await p.waitForSelector("#statsGrid .card:has-text('首演') .kv b:text-is('2')");

    step = "紀錄顯示兩筆且已重置篩選";
    await p.click("[data-tab=records]");
    await p.waitForSelector("#recBody tr:has-text('Older')");
    await p.waitForSelector("#recBody tr:has-text('Newest')");
    if (await p.locator("#recBody tr").count() !== 2) throw Error("row count mismatch");

    step = "重載後保留並重匯首演去重";
    await p.reload();
    await p.waitForSelector("#statsGrid .card:has-text('首演') .kv b:text-is('2')");
    await p.click("[data-tab=accounts]");
    await p.selectOption("#silverDirectPool", "debut");
    await paste("123|976|4001:" + tok);
    await p.waitForSelector("#silverDirectMsg.ok");
    const dupMsg = await p.innerText("#silverDirectMsg");
    if (!dupMsg.includes("重複 2 筆") || !dupMsg.includes("全部已匯入") || dupMsg.includes(tok)) {
      throw Error("dupMsg=" + dupMsg);
    }

    step = "單獨過期池明確提示";
    await p.selectOption("#silverDirectPool", "standard");
    await paste("123|976|1001:expired-token");
    await p.waitForSelector("#silverDirectMsg.err");
    const expMsg = await p.innerText("#silverDirectMsg");
    if (!expMsg.includes("代碼 -7399") || !expMsg.includes("新增 0 筆") || expMsg.includes("expired-token")) {
      throw Error("expMsg=" + expMsg);
    }

    step = "單獨空池明確提示";
    await p.selectOption("#silverDirectPool", "limited");
    await paste("123|976|2001:empty-token");
    await p.waitForSelector("#silverDirectMsg.err");
    const emptyMsg = await p.innerText("#silverDirectMsg");
    if (!emptyMsg.includes("官方回傳空清單") || !emptyMsg.includes("新增 0 筆")) {
      throw Error("emptyMsg=" + emptyMsg);
    }
  } finally { await browser.close(); }
})().catch(err => { console.error(step, err && err.message || err); process.exitCode = 1; });
