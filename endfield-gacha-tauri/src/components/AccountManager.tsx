import { useEffect, useState } from 'react'
import { Popconfirm, Spin } from 'antd'
import { DeleteOutlined, CheckCircleFilled, UserOutlined } from '@ant-design/icons'
import { api } from '../hooks/useTauri'
import type { Account } from '../types'

interface Props {
  activeUid: string
  onSelect:  (uid: string) => void
  refresh:   number
}

const SERVER_LABELS: Record<string, string> = {
  '1': '中國服',
  '2': '亞洲服',
  '3': '歐美服',
}

export default function AccountManager({ activeUid, onSelect, refresh }: Props) {
  const [accounts, setAccounts] = useState<Account[]>([])
  const [loading, setLoading]   = useState(false)

  const load = () => {
    setLoading(true)
    api.listAccounts().then(setAccounts).finally(() => setLoading(false))
  }

  useEffect(load, [refresh])

  if (loading) return <div style={{ textAlign: 'center', padding: 60 }}><Spin size="large" /></div>

  return (
    <div>
      <h2 style={{ color: '#e8e8e8', fontSize: 20, fontWeight: 700, marginTop: 0, marginBottom: 24 }}>
        帳號管理
      </h2>

      {accounts.length === 0 ? (
        <div className="empty-state">
          <div className="empty-icon">👤</div>
          <div className="empty-text">尚無帳號，請先同步</div>
        </div>
      ) : (
        <div>
          {accounts.map(acct => {
            const isActive = acct.uid === activeUid
            return (
              <div
                key={acct.id}
                className={`account-card ${isActive ? 'active' : ''}`}
                onClick={() => onSelect(acct.uid)}
                style={{ cursor: 'pointer' }}
              >
                {/* Avatar */}
                <div style={{
                  width: 44, height: 44, borderRadius: 10,
                  background: isActive
                    ? 'linear-gradient(135deg, #3b82f6, #2563eb)'
                    : 'linear-gradient(135deg, #2a2d3a, #1e2030)',
                  display: 'flex', alignItems: 'center', justifyContent: 'center',
                  fontSize: 20, color: isActive ? '#fff' : '#5a5f6e',
                  flexShrink: 0,
                }}>
                  <UserOutlined />
                </div>

                {/* Info */}
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <span style={{ fontSize: 15, fontWeight: 600, color: '#e0e0e0' }}>
                      {acct.account_name}
                    </span>
                    {isActive && (
                      <CheckCircleFilled style={{ color: '#3b82f6', fontSize: 14 }} />
                    )}
                  </div>
                  <div style={{ fontSize: 12, color: '#7a7f8e', marginTop: 2 }}>
                    UID: {acct.uid} · {SERVER_LABELS[acct.server_id] ?? `伺服器 ${acct.server_id}`}
                  </div>
                </div>

                {/* Timestamp */}
                <div style={{ fontSize: 12, color: '#5a5f6e', flexShrink: 0, textAlign: 'right' }}>
                  <div>{acct.updated_at?.slice(0, 10)}</div>
                  <div>{acct.updated_at?.slice(11, 19)}</div>
                </div>

                {/* Delete */}
                <Popconfirm
                  title="確定刪除此帳號及全部抽卡紀錄？"
                  onConfirm={(e) => {
                    e?.stopPropagation()
                    api.deleteAccount(acct.uid).then(load)
                  }}
                  onCancel={(e) => e?.stopPropagation()}
                >
                  <button
                    className="btn-secondary"
                    onClick={(e) => e.stopPropagation()}
                    style={{
                      padding: '6px 10px', color: '#ef4444',
                      border: '1px solid #3a2020', background: '#1a1418',
                    }}
                  >
                    <DeleteOutlined />
                  </button>
                </Popconfirm>
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}
