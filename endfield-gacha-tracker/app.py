"""
終末地抽卡統計工具 — 入口點
使用方式：
    python app.py           # 啟動 GUI
    python app.py --cli     # 純 CLI 模式（除錯用）
"""

import sys
import os

# 確保 src 模組可被匯入
sys.path.insert(0, os.path.dirname(__file__))


def run_gui():
    from src.ui.main_window import MainWindow
    app = MainWindow()
    app.run()


def run_cli():
    """CLI 模式：快速驗證資料流，不啟動 GUI。"""
    from src.db.repository import Repository
    from src.core.sync_service import SyncService
    from src.core.statistics import StatisticsEngine

    token = input('請貼上抽卡紀錄 URL 或 Token：').strip()
    uid   = input('UID（可留空）：').strip()

    if not token:
        print('Token 不可為空。')
        return

    repo  = Repository()
    syncs = SyncService(repo)
    stats = StatisticsEngine()

    print('\n開始全量同步...')
    result = syncs.full_sync(token, uid, role_id='', server_id='',
                             account_name=f'帳號_{uid or "cli"}',
                             progress_cb=print)
    print('\n同步結果：', result)

    pulls = repo.get_pulls(uid, '')
    if pulls:
        summary = stats.analyze_all_pools(pulls)
        for pool, s in summary.items():
            print(f'\n[{pool}]  總抽={s["total"]}  6★={s["six_star_count"]}  墊抽={s["pity_count"]}')
    else:
        print('尚無抽卡資料。')


if __name__ == '__main__':
    if '--cli' in sys.argv:
        run_cli()
    else:
        run_gui()
