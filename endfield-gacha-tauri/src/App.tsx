import { useState } from 'react'
import { ConfigProvider, theme } from 'antd'
import zhTW from 'antd/locale/zh_TW'
import {
  SyncOutlined,
  BarChartOutlined,
  HistoryOutlined,
  UnorderedListOutlined,
  UserOutlined,
} from '@ant-design/icons'
import SyncPanel      from './components/SyncPanel'
import StatsSummary   from './components/StatsSummary'
import PoolHistory    from './components/PoolHistory'
import RecordsTable   from './components/RecordsTable'
import AccountManager from './components/AccountManager'

const NAV_ITEMS = [
  { key: 'sync',     icon: <SyncOutlined />,           label: '同步紀錄' },
  { key: 'summary',  icon: <BarChartOutlined />,       label: '統計總覽' },
  { key: 'pool',     icon: <HistoryOutlined />,        label: '出貨歷史' },
  { key: 'records',  icon: <UnorderedListOutlined />,  label: '全部紀錄' },
  { key: 'accounts', icon: <UserOutlined />,           label: '帳號管理' },
]

export default function App() {
  const [activeUid, setActiveUid] = useState('')
  const [acctRefresh, setAcctRefresh] = useState(0)
  const [activeTab, setActiveTab] = useState('sync')

  const handleSyncDone = (uid: string) => {
    setActiveUid(uid)
    setAcctRefresh(n => n + 1)
  }

  const renderContent = () => {
    switch (activeTab) {
      case 'sync':
        return <SyncPanel onSyncDone={handleSyncDone} />
      case 'summary':
        return <StatsSummary uid={activeUid} />
      case 'pool':
        return <PoolHistory uid={activeUid} />
      case 'records':
        return <RecordsTable uid={activeUid} />
      case 'accounts':
        return (
          <AccountManager
            activeUid={activeUid}
            onSelect={setActiveUid}
            refresh={acctRefresh}
          />
        )
      default:
        return null
    }
  }

  return (
    <ConfigProvider
      locale={zhTW}
      theme={{
        algorithm: theme.darkAlgorithm,
        token: {
          colorBgContainer: '#161822',
          colorBgElevated: '#1e2030',
          colorBorder: '#2a2d3a',
          colorText: '#d0d4e0',
          colorTextSecondary: '#7a7f8e',
          colorPrimary: '#3b82f6',
          borderRadius: 8,
          fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'Microsoft JhengHei', sans-serif",
        },
        components: {
          Table: {
            headerBg: '#1a1d2a',
            headerColor: '#9a9fae',
            rowHoverBg: '#1a1d2a',
            borderColor: '#2a2d3a',
          },
          Input: {
            colorBgContainer: '#1e2030',
            activeBorderColor: '#3b82f6',
          },
          Select: {
            colorBgContainer: '#1e2030',
            optionSelectedBg: '#2a3a6e',
          },
          Card: {
            colorBgContainer: '#161822',
          },
          Button: {
            colorBgContainer: '#1e2030',
          },
        },
      }}
    >
      <div className="app-layout">
        {/* Sidebar */}
        <div className="app-sidebar">
          <div className="app-logo">
            <h2>終末地抽卡統計</h2>
            {activeUid && (
              <span className="uid-tag">UID: {activeUid}</span>
            )}
          </div>
          <nav className="app-nav">
            {NAV_ITEMS.map(item => (
              <div
                key={item.key}
                className={`nav-item ${activeTab === item.key ? 'active' : ''}`}
                onClick={() => setActiveTab(item.key)}
              >
                <span className="nav-icon">{item.icon}</span>
                {item.label}
              </div>
            ))}
          </nav>
        </div>

        {/* Main content */}
        <div className="app-content">
          {renderContent()}
        </div>
      </div>
    </ConfigProvider>
  )
}
