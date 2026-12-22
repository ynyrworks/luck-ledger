import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Account, Pull, PoolStats, SyncOptions, SyncResult, DetectResult, LogDiagnostic } from '../types'

export const api = {
  detectToken: () =>
    invoke<DetectResult>('detect_token'),

  scanLogPath: (path: string) =>
    invoke<DetectResult>('scan_log_path', { path }),

  diagnoseLog: () =>
    invoke<LogDiagnostic>('diagnose_log'),

  waitForToken: (currentToken: string) =>
    invoke<DetectResult>('wait_for_token', { currentToken }),

  syncGacha: (opts: SyncOptions) =>
    invoke<SyncResult>('sync_gacha', { opts }),

  getPulls: (uid: string, poolType?: string) =>
    invoke<Pull[]>('get_pulls', { uid, poolType }),

  getStatistics: (uid: string) =>
    invoke<Record<string, PoolStats>>('get_statistics', { uid }),

  listAccounts: () =>
    invoke<Account[]>('list_accounts'),

  deleteAccount: (uid: string) =>
    invoke<void>('delete_account', { uid }),

  exportCsv: (uid: string, path: string) =>
    invoke<void>('export_csv', { uid, path }),

  exportJson: (uid: string, path: string) =>
    invoke<void>('export_json', { uid, path }),
}

export function onSyncProgress(cb: (msg: string) => void) {
  return listen<string>('sync-progress', (e) => cb(e.payload))
}
