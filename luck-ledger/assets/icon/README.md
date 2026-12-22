# 程式圖示

原創圖示（不含任何遊戲的角色、標誌、貨幣或卡片樣式）。選用 B「翻開手帳跳出金色星光」。

| 檔案 | 用在 |
|---|---|
| `b-sparkle-small.svg` | 16、20、24 px（簡化版：只留手帳輪廓與星光） |
| `b-sparkle-mid.svg` | 32、40、48 px，以及程式內左上角 |
| `b-sparkle.svg` | 64 px 以上、安裝檔、README |
| `a-gauge*.svg`、`c-bookmark*.svg` | 沒選用的兩個方向（留作對照） |

重新產生：

```
node gen-svg.cjs .     # 由產生器輸出全部 SVG
# 各尺寸轉 PNG（任何 SVG 轉檔工具皆可，這次用 resvg 0.45）後：
node mkico.cjs ../../src-tauri/icons/icon.ico 16.png 20.png 24.png 32.png 40.png 48.png 64.png 128.png 256.png
```

`src-tauri/icons/` 的 PNG：32x32 用中尺寸版；64x64、128x128、128x128@2x（256）、icon.png（512）用完整版。
