# 更新公開用的 public 分支：取目前 HEAD 的內容，去掉只給開發用的檔案，在 public 上加一個提交。
#
# - 第一次執行：建立沒有父提交的 public 分支（只有一個提交）。
# - 之後每次發佈再執行：在 public 上接一個新提交；內容和上次相同就不動。
# - 只用暫時索引、git write-tree 與 git commit-tree，不切換分支、不碰目前的工作區與索引。
# - 作者沿用 HEAD 提交的作者（必須是 GitHub 的 noreply 信箱）。
# - 只更新本機分支，不會 push；推到公開儲存庫請自己執行 git push public-repo public（origin 是私人的開發儲存庫）。
#
# 用法（PowerShell 7）：
#   .\scripts\public-branch.ps1                      # 提交訊息用預設的「歐非手帳 <版本>」
#   .\scripts\public-branch.ps1 -Message '…'          # 自訂提交訊息（繁體中文）
param(
  [string]$Message
)
$ErrorActionPreference = 'Stop'
$app = Split-Path -Parent $PSScriptRoot
# git 一律在儲存庫根目錄執行：路徑規則與 ls-tree 都是相對於目前資料夾
# （往上找 .git，不解析 git 的輸出：從其他終端機啟動時，中文路徑可能被錯誤的字碼頁弄亂）
$root = $app
while ($root -and -not (Test-Path (Join-Path $root '.git'))) { $root = Split-Path -Parent $root }
if (-not $root) { throw "找不到 git 儲存庫" }
$git = { & git -C $root @args; if ($LASTEXITCODE) { throw "git $($args -join ' ') 失敗" } }

# 不放進公開版的路徑（相對於儲存庫根目錄）
$exclude = @('.claude', '.crew', 'CLAUDE.md', 'docs/unified-design.md', 'endfield-gacha-go/silver-palace-research.md')

$head = (& $git rev-parse HEAD).Trim()
$dirty = & git -C $root status --porcelain --untracked-files=no
if ($dirty) { Write-Warning 'public 用的是 HEAD 已提交的內容；工作區裡還沒提交的修改不會包含進去。' }

$conf = Get-Content -Raw (Join-Path $app 'src-tauri\tauri.conf.json') | ConvertFrom-Json
$ver = $conf.version

# ── 用暫時索引組出公開版的樹 ──
$tmpIndex = Join-Path ([IO.Path]::GetTempPath()) "luckledger-public-$PID.index"
$savedIndex = $env:GIT_INDEX_FILE
try {
  $env:GIT_INDEX_FILE = $tmpIndex
  & $git read-tree $head
  & $git rm -r --cached --quiet --ignore-unmatch -- @($exclude | ForEach-Object { ":(top)$_" }) | Out-Null
  $tree = (& $git write-tree).Trim()
} finally {
  if ($null -eq $savedIndex) { Remove-Item Env:GIT_INDEX_FILE -ErrorAction SilentlyContinue } else { $env:GIT_INDEX_FILE = $savedIndex }
  Remove-Item $tmpIndex -Force -ErrorAction SilentlyContinue
}

# 確認真的沒有留下
$names = & $git ls-tree -r --full-tree --name-only $tree
foreach ($e in $exclude) {
  if ($names | Where-Object { $_ -eq $e -or $_.StartsWith("$e/") }) { throw "公開版的樹裡還有 $e，已中止" }
}

$parent = (& git -C $root rev-parse --verify --quiet 'refs/heads/public^{commit}')
$parent = if ($parent) { $parent.Trim() } else { '' }
if ($parent -and ((& $git rev-parse "$parent^{tree}").Trim() -eq $tree)) {
  Write-Output "public 已經是最新內容（$parent），沒有新增提交。"
  exit 0
}

# ── 作者 ──
$an = (& $git log -1 --format=%an $head).Trim()
$ae = (& $git log -1 --format=%ae $head).Trim()
if ($ae -notmatch '@users\.noreply\.github\.com$') { throw "HEAD 的作者信箱不是 GitHub noreply（$ae），已中止" }

if (-not $Message) {
  $Message = if ($parent) { "歐非手帳 $ver" } else { "歐非手帳 ${ver}：第一個公開版" }
}
$msgFile = Join-Path ([IO.Path]::GetTempPath()) "luckledger-public-$PID.msg"
$saved = @{}
foreach ($k in 'GIT_AUTHOR_NAME', 'GIT_AUTHOR_EMAIL', 'GIT_COMMITTER_NAME', 'GIT_COMMITTER_EMAIL') { $saved[$k] = [Environment]::GetEnvironmentVariable($k) }
try {
  [IO.File]::WriteAllText($msgFile, "$Message`n", [Text.UTF8Encoding]::new($false))
  $env:GIT_AUTHOR_NAME = $an; $env:GIT_AUTHOR_EMAIL = $ae
  $env:GIT_COMMITTER_NAME = $an; $env:GIT_COMMITTER_EMAIL = $ae
  $parentArgs = if ($parent) { @('-p', $parent) } else { @() }
  $commit = (& $git commit-tree $tree @parentArgs -F $msgFile).Trim()
} finally {
  Remove-Item $msgFile -Force -ErrorAction SilentlyContinue
  foreach ($k in $saved.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k]) }
}

# 用舊值保護：別人同時改了 public 就失敗，不會蓋掉
$old = if ($parent) { $parent } else { '0' * $commit.Length }
& $git update-ref -m "public-branch: $ver" refs/heads/public $commit $old
Write-Output "public 已更新：$commit（$(if ($parent) { "接在 $parent 之後" } else { '新建，沒有父提交' })）"
Write-Output "檔案數：$(@($names).Count)。推到公開儲存庫：git push public-repo public"
