export interface Account {
  id: number
  account_name: string
  uid: string
  server_id: string
  token_hint: string
  updated_at: string
}

export interface Pull {
  uid: string
  server_id: string
  pool_type: string
  seq_id: string
  char_id: string
  char_name: string
  rarity: number
  is_new: boolean
  gacha_ts: string
  pool_id: string
  pool_name: string
}

export interface SixStarRecord {
  char_name: string
  gacha_ts: string
  pulls_to_get: number
  pool_name: string
}

export interface PoolStats {
  pool_type: string
  total: number
  rarity_count: Record<string, number>
  six_star_count: number
  avg_pulls_per_6star: number | null
  pity_count: number
  hard_pity: number
  pity_pct: number
  last_6star: SixStarRecord | null
  six_star_history: SixStarRecord[]
}

export interface DetectResult {
  token: string
  server_id: string
}

export interface LogDiagnostic {
  log_path: string
  log_mtime: string
  total_lines: number
  url_lines: number
  last_url_lines: string[]
  detected: string | null
  scanned_paths: string[]
}

export interface SyncOptions {
  token: string
  server_id: string
  uid: string
  account_name: string
  mode: 'full' | 'incremental'
  lang: string
}

export interface PoolSyncResult {
  pool_type: string
  inserted: number
  error?: string
}

export interface SyncResult {
  total_inserted: number
  pool_results: PoolSyncResult[]
  errors: string[]
}

export const POOL_LABELS: Record<string, string> = {
  character_special:  '限定尋訪',
  character_standard: '基礎尋訪',
  character_beginner: '啟程尋訪',
  all:                '全部',
}

export const POOL_ORDER = [
  'character_special', 'character_standard', 'character_beginner',
]
