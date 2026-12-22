// 只給單元測試用（theme.test.ts 讀 app.css）：專案沒有裝 @types/node，這裡宣告用到的那一個函式。
declare module "node:fs" {
  export function readFileSync(path: string | URL, encoding: "utf8"): string;
}
