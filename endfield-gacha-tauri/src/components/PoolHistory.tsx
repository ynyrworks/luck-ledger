import { useEffect, useState } from 'react'
import { Select, Tag, Spin } from 'antd'
import { api } from '../hooks/useTauri'
import type { PoolStats } from '../types'
import { POOL_LABELS, POOL_ORDER } from '../types'

interface Props { uid: string }

export default function PoolHistory({ uid }: Props) {
  const [stats, setStats]   = useState<Record<string, PoolStats> | null>(null)
  const [pool, setPool]     = useState('character_special')
  const [loading, setLoading] = useState(false)

  useEffect(() => {
    if (!uid) return
    setLoading(true)
    api.getStatistics(uid).then(setStats).finally(() => setLoading(false))
  }, [uid])

  if (!uid) return (
    <div className="empty-state">
      <div className="empty-icon">🕰️</div>
      <div className="empty-text">請先同步或選擇帳號</div>
    </div>
  )
  if (loading) return <div style={{ textAlign: 'center', padding: 60 }}><Spin size="large" /></div>

  const current = stats?.[pool]
  const history = current?.six_star_history ?? []

  return (
    <div>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 24 }}>
        <h2 style={{ color: '#e8e8e8', fontSize: 20, fontWeight: 700, margin: 0 }}>
          6★ 出貨歷史
        </h2>
        <Select
          value={pool}
          onChange={setPool}
          style={{ width: 160 }}
          options={POOL_ORDER.map(pt => ({ label: POOL_LABELS[pt], value: pt }))}
        />
      </div>

      {history.length === 0 ? (
        <div className="empty-state">
          <div className="empty-icon">✨</div>
          <div className="empty-text">此池尚無 6★ 紀錄</div>
        </div>
      ) : (
        <div className="six-star-timeline">
          {[...history].reverse().map((r, i) => (
            <div className="timeline-item" key={i}>
              {/* Number */}
              <div style={{
                width: 32, height: 32, borderRadius: '50%',
                background: 'linear-gradient(135deg, #c8a200, #a07800)',
                display: 'flex', alignItems: 'center', justifyContent: 'center',
                fontSize: 13, fontWeight: 700, color: '#fff', flexShrink: 0,
              }}>
                {history.length - i}
              </div>

              {/* Avatar */}
              <div className="char-avatar r6">
                {r.char_name.charAt(0)}
              </div>

              {/* Info */}
              <div style={{ flex: 1 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  <span style={{ fontSize: 15, fontWeight: 600, color: '#f0c040' }}>
                    {r.char_name}
                  </span>
                  {r.pool_name && (
                    <Tag
                      color="blue"
                      style={{ fontSize: 11, lineHeight: '18px', padding: '0 6px' }}
                    >
                      {r.pool_name}
                    </Tag>
                  )}
                </div>
                <div style={{ fontSize: 12, color: '#7a7f8e', marginTop: 2 }}>
                  {r.gacha_ts?.slice(0, 10)}
                </div>
              </div>

              {/* Pulls count */}
              <div style={{ textAlign: 'right', flexShrink: 0 }}>
                <div style={{
                  fontSize: 20, fontWeight: 700,
                  color: r.pulls_to_get >= 60 ? '#ef4444' : r.pulls_to_get >= 40 ? '#f59e0b' : '#22c55e',
                }}>
                  {r.pulls_to_get}
                </div>
                <div style={{ fontSize: 11, color: '#7a7f8e' }}>抽</div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}
