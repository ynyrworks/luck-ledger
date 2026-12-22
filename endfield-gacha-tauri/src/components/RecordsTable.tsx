import { useEffect, useState } from 'react'
import { Table, Input, Select, Tag } from 'antd'
import { DownloadOutlined } from '@ant-design/icons'
import { save as saveDialog } from '@tauri-apps/plugin-dialog'
import { api } from '../hooks/useTauri'
import type { Pull } from '../types'
import { POOL_LABELS, POOL_ORDER } from '../types'

interface Props { uid: string }

const RARITY_COLOR: Record<number, string> = { 6: '#f0c040', 5: '#c77dff', 4: '#6ca6e0' }
const RARITY_CLASS: Record<number, string> = { 6: 'r6', 5: 'r5', 4: 'r4' }

export default function RecordsTable({ uid }: Props) {
  const [pulls, setPulls]         = useState<Pull[]>([])
  const [filtered, setFiltered]   = useState<Pull[]>([])
  const [loading, setLoading]     = useState(false)
  const [keyword, setKeyword]     = useState('')
  const [rarity, setRarity]       = useState<number | null>(null)
  const [poolFilter, setPool]     = useState<string | null>(null)

  useEffect(() => {
    if (!uid) return
    setLoading(true)
    api.getPulls(uid).then(data => {
      const sorted = [...data].reverse()
      setPulls(sorted)
      setFiltered(sorted)
    }).finally(() => setLoading(false))
  }, [uid])

  useEffect(() => {
    let data = pulls
    if (keyword)    data = data.filter(r => r.char_name.toLowerCase().includes(keyword.toLowerCase()))
    if (rarity)     data = data.filter(r => r.rarity === rarity)
    if (poolFilter) data = data.filter(r => r.pool_type === poolFilter)
    setFiltered(data)
  }, [keyword, rarity, poolFilter, pulls])

  const handleExportCsv = async () => {
    const path = await saveDialog({ filters: [{ name: 'CSV', extensions: ['csv'] }] })
    if (!path) return
    await api.exportCsv(uid, path as string)
  }

  const handleExportJson = async () => {
    const path = await saveDialog({ filters: [{ name: 'JSON', extensions: ['json'] }] })
    if (!path) return
    await api.exportJson(uid, path as string)
  }

  if (!uid) return (
    <div className="empty-state">
      <div className="empty-icon">📝</div>
      <div className="empty-text">請先同步或選擇帳號</div>
    </div>
  )

  const columns = [
    {
      title: '角色', dataIndex: 'char_name', key: 'char_name',
      render: (v: string, r: Pull) => (
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <div className={`char-avatar ${RARITY_CLASS[r.rarity] ?? ''}`}>
            {v.charAt(0)}
          </div>
          <div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <span style={{ color: RARITY_COLOR[r.rarity] ?? '#d0d4e0', fontWeight: r.rarity >= 5 ? 600 : 400 }}>
                {v}
              </span>
              <span style={{ color: RARITY_COLOR[r.rarity] ?? '#7a7f8e', fontSize: 12 }}>{r.rarity}★</span>
              {r.is_new && <Tag color="green" style={{ fontSize: 10, lineHeight: '16px', padding: '0 4px' }}>NEW</Tag>}
            </div>
            <div style={{ fontSize: 11, color: '#5a5f6e' }}>
              {r.pool_name || POOL_LABELS[r.pool_type] || r.pool_type}
            </div>
          </div>
        </div>
      ),
    },
    {
      title: '時間', dataIndex: 'gacha_ts', key: 'gacha_ts', width: 160,
      render: (v: string) => (
        <span style={{ fontSize: 12, color: '#7a7f8e' }}>{v?.slice(0, 19)}</span>
      ),
    },
  ]

  return (
    <div>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 20 }}>
        <h2 style={{ color: '#e8e8e8', fontSize: 20, fontWeight: 700, margin: 0 }}>
          全部紀錄
        </h2>
        <div style={{ display: 'flex', gap: 6 }}>
          <button className="btn-secondary" onClick={handleExportCsv} style={{ padding: '6px 14px', fontSize: 13 }}>
            <DownloadOutlined /> CSV
          </button>
          <button className="btn-secondary" onClick={handleExportJson} style={{ padding: '6px 14px', fontSize: 13 }}>
            <DownloadOutlined /> JSON
          </button>
        </div>
      </div>

      {/* Filters */}
      <div className="filter-bar">
        <Input.Search
          placeholder="搜尋角色名稱"
          value={keyword} onChange={e => setKeyword(e.target.value)}
          style={{ width: 180 }} size="small" allowClear
        />
        <Select placeholder="星級" allowClear size="small" style={{ width: 90 }}
          value={rarity} onChange={setRarity}
          options={[6,5,4].map(r => ({ label: `${r}★`, value: r }))}
        />
        <Select placeholder="卡池" allowClear size="small" style={{ width: 130 }}
          value={poolFilter} onChange={setPool}
          options={POOL_ORDER.map(pt => ({ label: POOL_LABELS[pt], value: pt }))}
        />
        <span style={{ fontSize: 12, color: '#7a7f8e', marginLeft: 'auto' }}>
          共 {filtered.length} 筆
        </span>
      </div>

      <div className="dark-table">
        <Table<Pull>
          dataSource={filtered}
          columns={columns}
          rowKey="seq_id"
          size="small"
          loading={loading}
          pagination={{
            pageSize: 50,
            showSizeChanger: true,
            showTotal: t => `共 ${t} 筆`,
            size: 'small',
          }}
          scroll={{ y: 480 }}
          rowClassName={(r) => r.rarity === 6 ? 'row-6star' : ''}
        />
      </div>
    </div>
  )
}
