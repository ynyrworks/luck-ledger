import { useEffect, useState } from 'react'
import { Spin } from 'antd'
import { api } from '../hooks/useTauri'
import type { PoolStats } from '../types'
import { POOL_LABELS, POOL_ORDER } from '../types'

interface Props { uid: string }

function PityBar({ count, max }: { count: number; max: number }) {
  const pct = Math.min((count / max) * 100, 100)
  const level = pct >= 80 ? 'danger' : pct >= 50 ? 'warn' : 'safe'
  return (
    <div className="pity-bar-wrap">
      <div className="pity-bar-label">
        <span>墊抽進度</span>
        <span>{count} / {max}</span>
      </div>
      <div className="pity-bar">
        <div className={`pity-bar-fill ${level}`} style={{ width: `${pct}%` }} />
      </div>
    </div>
  )
}

export default function StatsSummary({ uid }: Props) {
  const [stats, setStats]     = useState<Record<string, PoolStats> | null>(null)
  const [loading, setLoading] = useState(false)

  useEffect(() => {
    if (!uid) return
    setLoading(true)
    api.getStatistics(uid).then(setStats).finally(() => setLoading(false))
  }, [uid])

  if (!uid) return (
    <div className="empty-state">
      <div className="empty-icon">📊</div>
      <div className="empty-text">請先同步或選擇帳號</div>
    </div>
  )
  if (loading) return <div style={{ textAlign: 'center', padding: 60 }}><Spin size="large" /></div>
  if (!stats || !stats.all || stats.all.total === 0) return (
    <div className="empty-state">
      <div className="empty-icon">📋</div>
      <div className="empty-text">尚無尋訪資料</div>
    </div>
  )

  const overall = stats.all

  return (
    <div>
      <h2 style={{ color: '#e8e8e8', fontSize: 20, fontWeight: 700, marginTop: 0, marginBottom: 24 }}>
        統計總覽
      </h2>

      {/* Overall stats */}
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 12, marginBottom: 24 }}>
        <div className="stat-card">
          <div className="stat-label">總抽數</div>
          <div className="stat-value">{overall.total}</div>
        </div>
        <div className="stat-card">
          <div className="stat-label">6★ 總數</div>
          <div className="stat-value" style={{ color: '#f0c040' }}>{overall.six_star_count}</div>
        </div>
        <div className="stat-card">
          <div className="stat-label">平均出 6★</div>
          <div className="stat-value">
            {overall.avg_pulls_per_6star?.toFixed(1) ?? '—'}
            {overall.avg_pulls_per_6star && <span className="stat-suffix">抽</span>}
          </div>
        </div>
        <div className="stat-card">
          <div className="stat-label">目前墊抽</div>
          <div className="stat-value">{overall.pity_count}</div>
        </div>
      </div>

      {/* Per-pool stats */}
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(300px, 1fr))', gap: 16 }}>
        {POOL_ORDER.filter(pt => stats[pt]?.total > 0).map(pt => {
          const s = stats[pt]
          return (
            <div className="pool-card" key={pt}>
              <div className="pool-card-header">
                <span className="pool-card-title">{POOL_LABELS[pt]}</span>
                <span className="pool-card-count">{s.total} 抽</span>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 16 }}>
                <div>
                  <div style={{ color: '#7a7f8e', fontSize: 12, marginBottom: 4 }}>6★ 次數</div>
                  <div style={{ fontSize: 28, fontWeight: 700, color: '#f0c040' }}>
                    {s.six_star_count}
                  </div>
                  <div style={{ fontSize: 12, color: '#7a7f8e', marginTop: 2 }}>
                    平均 {s.avg_pulls_per_6star?.toFixed(1) ?? '—'} 抽/次
                  </div>
                </div>
                <div>
                  <PityBar count={s.pity_count} max={s.hard_pity} />
                </div>
              </div>

              {s.last_6star && (
                <div style={{ marginTop: 16, paddingTop: 12, borderTop: '1px solid #2a2d3a' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                    <div className="char-avatar r6" style={{ width: 28, height: 28, fontSize: 12 }}>
                      {s.last_6star.char_name.charAt(0)}
                    </div>
                    <div>
                      <div style={{ fontSize: 13, fontWeight: 600, color: '#f0c040' }}>
                        {s.last_6star.char_name}
                      </div>
                      <div style={{ fontSize: 11, color: '#7a7f8e' }}>
                        {s.last_6star.gacha_ts?.slice(0, 10)} · {s.last_6star.pulls_to_get} 抽
                      </div>
                    </div>
                  </div>
                </div>
              )}
            </div>
          )
        })}
      </div>
    </div>
  )
}
