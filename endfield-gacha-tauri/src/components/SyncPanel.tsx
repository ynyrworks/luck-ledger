import { useState, useEffect, useRef } from 'react'
import { Input, Select, Tag, Spin, Collapse } from 'antd'
import {
  SyncOutlined, SearchOutlined, FolderOpenOutlined,
  CheckCircleFilled, CloseCircleFilled,
  RadarChartOutlined, EyeOutlined,
} from '@ant-design/icons'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import { api, onSyncProgress } from '../hooks/useTauri'
import type { SyncResult, LogDiagnostic } from '../types'
import { POOL_LABELS } from '../types'

const { TextArea } = Input

interface Props {
  onSyncDone: (uid: string) => void
}

export default function SyncPanel({ onSyncDone }: Props) {
  const [token, setToken]           = useState('')
  const [serverId, setServerId]     = useState('3')
  const [uid, setUid]               = useState('')
  const [accountName, setName]      = useState('')
  const [mode, setMode]             = useState<'full' | 'incremental'>('full')
  const [detecting, setDetecting]   = useState(false)
  const [watching, setWatching]     = useState(false)
  const [syncing, setSyncing]       = useState(false)
  const [logs, setLogs]             = useState<string[]>([])
  const [result, setResult]         = useState<SyncResult | null>(null)
  const [error, setError]           = useState<string | null>(null)
  const [diag, setDiag]             = useState<LogDiagnostic | null>(null)
  const [diagLoading, setDiagLoading] = useState(false)
  const logRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const unlisten = onSyncProgress((msg) => {
      setLogs(prev => [...prev.slice(-200), msg])
    })
    return () => { unlisten.then(fn => fn()) }
  }, [])

  useEffect(() => {
    if (logRef.current) logRef.current.scrollTop = logRef.current.scrollHeight
  }, [logs])

  const addLog = (msg: string) => setLogs(prev => [...prev, msg])

  // 一般偵測（單次）
  const handleDetect = async () => {
    setDetecting(true)
    setError(null)
    try {
      const info = await api.detectToken()
      setToken(info.token)
      setServerId(info.server_id)
      addLog(`偵測成功！server_id=${info.server_id}`)
    } catch (e: unknown) {
      setError(String(e))
    } finally {
      setDetecting(false)
    }
  }

  // 監聽模式：等遊戲寫入新 token（最多 120 秒）
  const handleWatch = async () => {
    setWatching(true)
    setError(null)
    addLog('⏳ 監聽模式啟動，請立即在遊戲中開啟「尋訪詳情」…（最多等 120 秒）')
    try {
      const info = await api.waitForToken(token)
      setToken(info.token)
      setServerId(info.server_id)
      addLog(`✅ 偵測到新 token！server_id=${info.server_id}，立即同步中…`)
      // 自動觸發同步
      await doSync(info.token, info.server_id)
    } catch (e: unknown) {
      setError(String(e))
    } finally {
      setWatching(false)
    }
  }

  const handleScanPath = async () => {
    try {
      const dir = await openDialog({
        directory: true,
        title: '選擇遊戲資料目錄（含 sdklogs 子目錄）',
      })
      if (!dir) return
      const info = await api.scanLogPath(dir as string)
      setToken(info.token)
      setServerId(info.server_id)
      addLog(`掃描成功：${dir}，server_id=${info.server_id}`)
    } catch (e: unknown) {
      setError(String(e))
    }
  }

  const handleDiagnose = async () => {
    setDiagLoading(true)
    try {
      const d = await api.diagnoseLog()
      setDiag(d)
    } finally {
      setDiagLoading(false)
    }
  }

  const handleSync = async () => {
    if (!token.trim()) { setError('請先偵測或手動填入 Token。'); return }
    await doSync(token, serverId)
  }

  const doSync = async (tok: string, sid: string) => {
    setSyncing(true)
    setResult(null)
    setError(null)
    setLogs(prev => [...prev, '開始同步…'])
    try {
      const res = await api.syncGacha({
        token: tok.trim(),
        server_id: sid,
        uid,
        account_name: accountName,
        mode,
        lang: 'zh-tw',
      })
      setResult(res)
      if (uid || res.total_inserted > 0) {
        onSyncDone(uid || `user_${tok.trim().slice(0, 8)}`)
      }
    } catch (e: unknown) {
      setError(String(e))
    } finally {
      setSyncing(false)
    }
  }

  const busy = detecting || watching || syncing

  return (
    <div style={{ maxWidth: 680 }}>
      <h2 style={{ color: '#e8e8e8', fontSize: 20, fontWeight: 700, marginTop: 0, marginBottom: 24 }}>
        同步尋訪紀錄
      </h2>

      {/* Step 1: Token */}
      <div className="step-card">
        <div className="step-card-title">
          <span className="step-number">1</span>
          取得 Token
        </div>

        {/* 推薦方式：監聽 */}
        <div style={{
          background: 'linear-gradient(135deg, #1a2a1a, #0f1a0f)',
          border: '1px solid #2a4a2a', borderRadius: 8, padding: '14px 16px', marginBottom: 14,
        }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 6 }}>
            <span style={{ color: '#22c55e', fontWeight: 600, fontSize: 13 }}>★ 推薦做法：監聽模式</span>
          </div>
          <p style={{ color: '#9a9fae', fontSize: 12, margin: '0 0 10px' }}>
            1. 點擊下方按鈕啟動監聽<br />
            2. 立刻切換到遊戲，開啟「尋訪詳情」<br />
            3. 程式自動偵測到新 token 後立即同步
          </p>
          <button
            className="btn-primary"
            onClick={handleWatch}
            disabled={busy}
            style={{ background: 'linear-gradient(135deg, #16a34a, #15803d)' }}
          >
            {watching ? <><Spin size="small" /> 監聽中…請去遊戲開啟尋訪詳情</> : <><EyeOutlined /> 監聽並自動同步</>}
          </button>
        </div>

        <div style={{ color: '#5a5f6e', fontSize: 12, textAlign: 'center', margin: '12px 0', display: 'flex', alignItems: 'center', gap: 8 }}>
          <div style={{ flex: 1, height: 1, background: '#2a2d3a' }} />
          或手動操作
          <div style={{ flex: 1, height: 1, background: '#2a2d3a' }} />
        </div>

        <div style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
          <button className="btn-secondary" onClick={handleDetect} disabled={busy} style={{ fontSize: 13, padding: '7px 14px' }}>
            {detecting ? <Spin size="small" /> : <SearchOutlined />}
            立即偵測
          </button>
          <button className="btn-secondary" onClick={handleScanPath} disabled={busy} style={{ fontSize: 13, padding: '7px 14px' }}>
            <FolderOpenOutlined /> 掃描路徑
          </button>
          <button className="btn-secondary" onClick={handleDiagnose} disabled={busy || diagLoading} style={{ fontSize: 13, padding: '7px 14px' }}>
            {diagLoading ? <Spin size="small" /> : <RadarChartOutlined />} 診斷日誌
          </button>
        </div>

        <TextArea
          rows={2}
          value={token}
          onChange={e => setToken(e.target.value)}
          placeholder="或手動貼上 u8_token"
          allowClear
          style={{ background: '#1e2030', borderColor: '#2a2d3a', color: '#d0d4e0', fontSize: 12 }}
        />
      </div>

      {/* 診斷面板 */}
      {diag && (
        <div style={{
          background: '#0d0f16', border: '1px solid #2a3a4a', borderRadius: 10,
          padding: 16, marginBottom: 16, fontSize: 12, color: '#9a9fae',
        }}>
          <div style={{ fontWeight: 600, color: '#e0e0e0', marginBottom: 8 }}>📋 日誌診斷結果</div>

          {diag.log_path ? (
            <>
              <div style={{ marginBottom: 4 }}>
                <span style={{ color: '#7a7f8e' }}>路徑：</span>
                <span style={{ color: '#a0c4ff', wordBreak: 'break-all' }}>{diag.log_path}</span>
              </div>
              <div style={{ marginBottom: 4 }}>
                <span style={{ color: '#7a7f8e' }}>最後修改：</span>
                <span style={{ color: diag.url_lines > 0 ? '#22c55e' : '#f59e0b' }}>{diag.log_mtime}</span>
              </div>
              <div style={{ marginBottom: 8 }}>
                <span style={{ color: '#7a7f8e' }}>含遊戲 URL 行數：</span>
                <span style={{ color: diag.url_lines > 0 ? '#22c55e' : '#ef4444' }}>{diag.url_lines} 筆</span>
                <span style={{ color: '#5a5f6e' }}>（總行數：{diag.total_lines}）</span>
              </div>

              {diag.url_lines === 0 && (
                <div style={{ color: '#f87171', background: '#2a1414', borderRadius: 6, padding: '8px 12px', marginBottom: 8 }}>
                  ⚠️ 日誌中沒有找到任何遊戲 URL！<br />
                  可能原因：<br />
                  · 遊戲版本更新後不再寫入此日誌<br />
                  · 尚未在遊戲內開啟「尋訪詳情」<br />
                  · 日誌路徑不符合（試試「掃描路徑」）
                </div>
              )}

              {diag.last_url_lines.length > 0 && (
                <Collapse
                  ghost
                  items={[{
                    key: '1',
                    label: <span style={{ color: '#7a7f8e', fontSize: 12 }}>最後幾筆 URL 記錄（token 已遮蓋）</span>,
                    children: (
                      <div style={{ fontFamily: 'monospace', fontSize: 11, color: '#7a9fbe', wordBreak: 'break-all' }}>
                        {diag.last_url_lines.map((l, i) => (
                          <div key={i} style={{ marginBottom: 4 }}>{l}</div>
                        ))}
                      </div>
                    ),
                  }]}
                />
              )}

              {diag.detected
                ? <div style={{ color: '#22c55e' }}>✅ 成功解析：{diag.detected}</div>
                : <div style={{ color: '#ef4444' }}>❌ 無法從日誌解析出有效 token</div>
              }
            </>
          ) : (
            <>
              <div style={{ color: '#ef4444', marginBottom: 8 }}>❌ 找不到日誌檔案</div>
              {diag.scanned_paths.map((p, i) => (
                <div key={i} style={{ fontSize: 11, color: '#5a5f6e', wordBreak: 'break-all' }}>{p}</div>
              ))}
            </>
          )}
        </div>
      )}

      {/* Step 2: Sync */}
      <div className="step-card">
        <div className="step-card-title">
          <span className="step-number">2</span>
          設定（使用監聽模式可跳過此步）
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12, marginBottom: 16 }}>
          <div>
            <label style={{ display: 'block', color: '#7a7f8e', fontSize: 12, marginBottom: 4 }}>伺服器</label>
            <Select value={serverId} onChange={setServerId} style={{ width: '100%' }} size="middle">
              <Select.Option value="2">亞洲服 (2)</Select.Option>
              <Select.Option value="3">歐美服 (3)</Select.Option>
              <Select.Option value="1">中國服 (1)</Select.Option>
            </Select>
          </div>
          <div>
            <label style={{ display: 'block', color: '#7a7f8e', fontSize: 12, marginBottom: 4 }}>同步模式</label>
            <Select value={mode} onChange={setMode} style={{ width: '100%' }} size="middle">
              <Select.Option value="full">全量同步</Select.Option>
              <Select.Option value="incremental">增量同步</Select.Option>
            </Select>
          </div>
          <div>
            <label style={{ display: 'block', color: '#7a7f8e', fontSize: 12, marginBottom: 4 }}>帳號名稱（選填）</label>
            <Input value={accountName} onChange={e => setName(e.target.value)} placeholder="自訂名稱"
              style={{ background: '#1e2030', borderColor: '#2a2d3a' }} />
          </div>
          <div>
            <label style={{ display: 'block', color: '#7a7f8e', fontSize: 12, marginBottom: 4 }}>UID（選填）</label>
            <Input value={uid} onChange={e => setUid(e.target.value)} placeholder="自動產生"
              style={{ background: '#1e2030', borderColor: '#2a2d3a' }} />
          </div>
        </div>

        <button
          className="btn-primary"
          onClick={handleSync}
          disabled={!token.trim() || busy}
          style={{ width: '100%', justifyContent: 'center', padding: '10px 20px', fontSize: 15 }}
        >
          {syncing ? <><Spin size="small" /> 同步中…</> : <><SyncOutlined /> 手動同步</>}
        </button>
      </div>

      {/* Progress log */}
      {(busy || logs.length > 0) && (
        <div ref={logRef} className="sync-log" style={{ marginBottom: 12 }}>
          {logs.map((l, i) => <div key={i} className="log-line">{l}</div>)}
        </div>
      )}

      {/* Result */}
      {result && (
        <div className={`result-alert ${result.errors.length > 0 ? 'error' : ''}`} style={{ marginTop: 0 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
            {result.errors.length > 0
              ? <CloseCircleFilled style={{ color: '#f59e0b', fontSize: 18 }} />
              : <CheckCircleFilled style={{ color: '#22c55e', fontSize: 18 }} />}
            <span style={{ color: '#e0e0e0', fontWeight: 600, fontSize: 15 }}>
              同步完成，共新增 {result.total_inserted} 筆
            </span>
          </div>
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginBottom: result.errors.length > 0 ? 10 : 0 }}>
            {result.pool_results.map(r => (
              <Tag
                key={r.pool_type}
                color={r.inserted >= 0 ? 'green' : 'red'}
                title={r.error ?? undefined}
                style={{ fontSize: 12, cursor: r.error ? 'help' : 'default' }}
              >
                {POOL_LABELS[r.pool_type] ?? r.pool_type}：
                {r.inserted >= 0 ? `+${r.inserted}` : '失敗'}
              </Tag>
            ))}
          </div>
          {result.errors.length > 0 && (
            <div style={{
              background: '#0d0f16', border: '1px solid #3a2a2a', borderRadius: 6,
              padding: '10px 12px', fontFamily: 'monospace', fontSize: 12, color: '#f87171',
              whiteSpace: 'pre-wrap', wordBreak: 'break-all',
            }}>
              {result.errors.join('\n')}
            </div>
          )}
        </div>
      )}

      {/* Error */}
      {error && (
        <div className="result-alert error" style={{ marginTop: 12 }}>
          <div style={{ display: 'flex', alignItems: 'flex-start', gap: 8 }}>
            <CloseCircleFilled style={{ color: '#ef4444', fontSize: 18, marginTop: 2 }} />
            <span style={{ color: '#f87171', fontSize: 13, whiteSpace: 'pre-wrap' }}>{error}</span>
          </div>
        </div>
      )}
    </div>
  )
}
