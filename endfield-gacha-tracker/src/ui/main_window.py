"""
MainWindow：Tkinter 主介面。
採用分頁設計：首頁 / 總覽 / 卡池 / 紀錄。
"""

import threading
import tkinter as tk
from tkinter import ttk, messagebox, filedialog

from src.core.statistics import StatisticsEngine
from src.core.sync_service import SyncService
from src.core.export_service import ExportService
from src.db.repository import Repository
from src.utils.security import extract_token_from_url, mask_token
from src.utils.diskcache import auto_find_gacha_url, scan_custom_path
from src.utils.logger import get_logger

logger = get_logger(__name__)

POOL_LABELS = {
    'character_up':       '限定角色池',
    'character_standard': '常設角色池',
    'weapon_up':          '限定武器池',
    'weapon_standard':    '常設武器池',
    'beginner':           '新手池',
    'all':                '全部',
}


class MainWindow:
    def __init__(self):
        self.repo    = Repository()
        self.sync    = SyncService(self.repo)
        self.stats   = StatisticsEngine()
        self.exports = ExportService()

        self.current_uid     = tk.StringVar()
        self.current_role_id = tk.StringVar()
        self._current_pulls: list[dict] = []

        self.root = tk.Tk()
        self.root.title('終末地抽卡統計工具')
        self.root.geometry('900x640')
        self.root.resizable(True, True)

        self._build_ui()
        self._refresh_account_list()

    # ── Build UI ────────────────────────────────────────────────────────────

    def _build_ui(self):
        self.notebook = ttk.Notebook(self.root)
        self.notebook.pack(fill=tk.BOTH, expand=True, padx=6, pady=6)

        self.tab_home    = ttk.Frame(self.notebook)
        self.tab_summary = ttk.Frame(self.notebook)
        self.tab_pool    = ttk.Frame(self.notebook)
        self.tab_records = ttk.Frame(self.notebook)

        self.notebook.add(self.tab_home,    text='  首頁  ')
        self.notebook.add(self.tab_summary, text='  總覽  ')
        self.notebook.add(self.tab_pool,    text='  卡池  ')
        self.notebook.add(self.tab_records, text='  紀錄  ')

        self._build_home_tab()
        self._build_summary_tab()
        self._build_pool_tab()
        self._build_records_tab()

    # ── 首頁 ────────────────────────────────────────────────────────────────

    def _build_home_tab(self):
        f = self.tab_home
        pad = {'padx': 10, 'pady': 5}

        # 自動偵測列
        auto_row = ttk.Frame(f)
        auto_row.pack(fill='x', **pad)
        ttk.Button(auto_row, text='自動偵測 URL（從遊戲快取）',
                   command=self._do_auto_detect).pack(side='left', padx=4)
        ttk.Button(auto_row, text='掃描自訂路徑...',
                   command=self._do_scan_custom).pack(side='left', padx=4)

        ttk.Label(f, text='或手動貼上抽卡紀錄 URL / Token：').pack(anchor='w', **pad)
        self.url_entry = tk.Text(f, height=3, wrap='word')
        self.url_entry.pack(fill='x', **pad)

        row = ttk.Frame(f)
        row.pack(fill='x', **pad)
        ttk.Label(row, text='帳號名稱（選填）：').pack(side='left')
        self.name_entry = ttk.Entry(row, width=20)
        self.name_entry.pack(side='left', padx=5)
        ttk.Label(row, text='UID（選填）：').pack(side='left')
        self.uid_entry = ttk.Entry(row, width=16)
        self.uid_entry.pack(side='left', padx=5)

        btn_row = ttk.Frame(f)
        btn_row.pack(fill='x', **pad)
        ttk.Button(btn_row, text='全量同步', command=self._do_full_sync).pack(side='left', padx=4)
        ttk.Button(btn_row, text='增量同步', command=self._do_incremental_sync).pack(side='left', padx=4)

        ttk.Separator(f, orient='horizontal').pack(fill='x', padx=10, pady=6)
        ttk.Label(f, text='已儲存帳號：').pack(anchor='w', **pad)

        acct_frame = ttk.Frame(f)
        acct_frame.pack(fill='both', expand=True, **pad)
        cols = ('name', 'uid', 'role_id', 'server_id', 'updated_at')
        self.acct_tree = ttk.Treeview(acct_frame, columns=cols, show='headings', height=6)
        for c, h in zip(cols, ('帳號名稱', 'UID', 'Role ID', '伺服器', '更新時間')):
            self.acct_tree.heading(c, text=h)
            self.acct_tree.column(c, width=140)
        self.acct_tree.pack(side='left', fill='both', expand=True)
        sb = ttk.Scrollbar(acct_frame, orient='vertical', command=self.acct_tree.yview)
        sb.pack(side='right', fill='y')
        self.acct_tree.configure(yscrollcommand=sb.set)
        self.acct_tree.bind('<<TreeviewSelect>>', self._on_account_select)

        acct_btn_row = ttk.Frame(f)
        acct_btn_row.pack(fill='x', **pad)
        ttk.Button(acct_btn_row, text='載入選定帳號', command=self._load_selected_account).pack(side='left', padx=4)
        ttk.Button(acct_btn_row, text='刪除選定帳號', command=self._delete_selected_account).pack(side='left', padx=4)

        ttk.Separator(f, orient='horizontal').pack(fill='x', padx=10, pady=2)
        self.log_text = tk.Text(f, height=6, state='disabled', bg='#1e1e1e', fg='#d4d4d4')
        self.log_text.pack(fill='both', expand=False, **pad)

    # ── 總覽 ────────────────────────────────────────────────────────────────

    def _build_summary_tab(self):
        f = self.tab_summary
        pad = {'padx': 12, 'pady': 6}

        ttk.Button(f, text='重新計算', command=self._refresh_summary).pack(anchor='ne', **pad)

        self.summary_text = tk.Text(f, state='disabled', font=('Consolas', 11), bg='#fafafa')
        self.summary_text.pack(fill='both', expand=True, **pad)

    # ── 卡池 ────────────────────────────────────────────────────────────────

    def _build_pool_tab(self):
        f = self.tab_pool
        pad = {'padx': 10, 'pady': 5}

        ctrl = ttk.Frame(f)
        ctrl.pack(fill='x', **pad)
        ttk.Label(ctrl, text='選擇卡池：').pack(side='left')
        self.pool_var = tk.StringVar(value='all')
        pool_options = list(POOL_LABELS.keys())
        pool_menu = ttk.Combobox(ctrl, textvariable=self.pool_var,
                                 values=pool_options, state='readonly', width=20)
        pool_menu.pack(side='left', padx=6)
        pool_menu.bind('<<ComboboxSelected>>', lambda e: self._refresh_pool_view())
        ttk.Button(ctrl, text='刷新', command=self._refresh_pool_view).pack(side='left')

        self.pool_text = tk.Text(f, state='disabled', font=('Consolas', 11), bg='#fafafa')
        self.pool_text.pack(fill='both', expand=True, **pad)

    # ── 紀錄 ────────────────────────────────────────────────────────────────

    def _build_records_tab(self):
        f = self.tab_records
        pad = {'padx': 10, 'pady': 5}

        ctrl = ttk.Frame(f)
        ctrl.pack(fill='x', **pad)
        ttk.Label(ctrl, text='篩選名稱：').pack(side='left')
        self.search_var = tk.StringVar()
        self.search_var.trace_add('write', lambda *_: self._apply_filter())
        ttk.Entry(ctrl, textvariable=self.search_var, width=16).pack(side='left', padx=4)

        ttk.Label(ctrl, text='星級：').pack(side='left')
        self.rarity_var = tk.StringVar(value='全部')
        ttk.Combobox(ctrl, textvariable=self.rarity_var,
                     values=['全部', '6★', '5★', '4★', '3★'],
                     state='readonly', width=6).pack(side='left', padx=4)
        self.rarity_var.trace_add('write', lambda *_: self._apply_filter())

        ttk.Label(ctrl, text='池別：').pack(side='left')
        self.filter_pool_var = tk.StringVar(value='全部')
        pool_vals = ['全部'] + list(POOL_LABELS.values())[:-1]
        ttk.Combobox(ctrl, textvariable=self.filter_pool_var,
                     values=pool_vals, state='readonly', width=12).pack(side='left', padx=4)
        self.filter_pool_var.trace_add('write', lambda *_: self._apply_filter())

        ttk.Button(ctrl, text='匯出 CSV', command=self._export_csv).pack(side='right', padx=4)
        ttk.Button(ctrl, text='匯出 JSON', command=self._export_json).pack(side='right', padx=4)

        cols = ('draw_time', 'pool_type', 'item_name', 'rarity', 'is_up')
        tree_frame = ttk.Frame(f)
        tree_frame.pack(fill='both', expand=True, **pad)
        self.rec_tree = ttk.Treeview(tree_frame, columns=cols, show='headings')
        for c, h, w in zip(cols, ('抽卡時間', '卡池', '名稱', '星級', 'UP'), (180, 120, 160, 60, 50)):
            self.rec_tree.heading(c, text=h)
            self.rec_tree.column(c, width=w)
        self.rec_tree.pack(side='left', fill='both', expand=True)
        sb = ttk.Scrollbar(tree_frame, orient='vertical', command=self.rec_tree.yview)
        sb.pack(side='right', fill='y')
        self.rec_tree.configure(yscrollcommand=sb.set)

        self.rec_count_label = ttk.Label(f, text='共 0 筆')
        self.rec_count_label.pack(anchor='e', padx=12)

    # ── 自動偵測 ────────────────────────────────────────────────────────────

    def _do_auto_detect(self):
        """從遊戲 Chromium webCache 自動偵測抽卡紀錄 URL。"""
        self._log('正在掃描遊戲快取...')
        def _scan():
            url = auto_find_gacha_url()
            if url:
                def _fill():
                    self.url_entry.delete('1.0', 'end')
                    self.url_entry.insert('1.0', url)
                    self._log('自動偵測成功，URL 已填入。')
                self.root.after(0, _fill)
            else:
                self.root.after(0, lambda: messagebox.showinfo(
                    '未找到',
                    '未在已知路徑找到抽卡紀錄 URL。\n\n'
                    '請確認：\n'
                    '1. 已在遊戲中開啟過抽卡紀錄頁面\n'
                    '2. 可改用「掃描自訂路徑」指定遊戲安裝目錄'
                ))
        threading.Thread(target=_scan, daemon=True).start()

    def _do_scan_custom(self):
        """讓使用者選擇遊戲安裝目錄後掃描 webCache。"""
        path = filedialog.askdirectory(title='選擇遊戲安裝目錄（含 webCaches 子目錄）')
        if not path:
            return
        self._log(f'掃描自訂路徑：{path}')
        def _scan():
            url = scan_custom_path(path)
            if url:
                def _fill():
                    self.url_entry.delete('1.0', 'end')
                    self.url_entry.insert('1.0', url)
                    self._log('掃描成功，URL 已填入。')
                self.root.after(0, _fill)
            else:
                self.root.after(0, lambda: messagebox.showwarning(
                    '未找到', f'在 {path} 中找不到有效的抽卡紀錄 URL。\n請確認路徑正確且已開啟過抽卡紀錄頁面。'
                ))
        threading.Thread(target=_scan, daemon=True).start()

    # ── 同步動作 ────────────────────────────────────────────────────────────

    def _parse_input(self):
        raw = self.url_entry.get('1.0', 'end').strip()
        if not raw:
            messagebox.showwarning('提示', '請先貼上抽卡紀錄 URL 或 Token。')
            return None, None, None, None
        info = extract_token_from_url(raw)
        token = info.get('token') or raw  # 若解析不到則視整段為 token
        uid     = self.uid_entry.get().strip() or info.get('uid', '')
        role_id = ''
        server_id = info.get('server_id', '')
        name = self.name_entry.get().strip() or f'帳號_{uid or "unknown"}'
        return token, uid, role_id, server_id, name

    def _do_full_sync(self):
        result = self._parse_input()
        if result[0] is None:
            return
        token, uid, role_id, server_id, name = result
        threading.Thread(
            target=self._run_sync,
            args=('full', token, uid, role_id, server_id, name),
            daemon=True,
        ).start()

    def _do_incremental_sync(self):
        result = self._parse_input()
        if result[0] is None:
            return
        token, uid, role_id, server_id, name = result
        threading.Thread(
            target=self._run_sync,
            args=('incremental', token, uid, role_id, server_id, name),
            daemon=True,
        ).start()

    def _run_sync(self, mode, token, uid, role_id, server_id, name):
        try:
            if mode == 'full':
                self.sync.full_sync(token, uid, role_id, server_id, name,
                                    progress_cb=self._log)
            else:
                self.sync.incremental_sync(token, uid, role_id, server_id,
                                           progress_cb=self._log)
            self.root.after(0, self._post_sync, uid, role_id)
        except Exception as e:
            self._log(f'同步失敗：{e}')

    def _post_sync(self, uid, role_id):
        self._refresh_account_list()
        self.current_uid.set(uid)
        self.current_role_id.set(role_id)
        self._load_pulls()
        self._refresh_summary()
        self._log('同步完成！')

    # ── 帳號管理 ────────────────────────────────────────────────────────────

    def _refresh_account_list(self):
        self.acct_tree.delete(*self.acct_tree.get_children())
        for acct in self.repo.list_accounts():
            self.acct_tree.insert('', 'end', values=(
                acct['account_name'], acct['uid'], acct['role_id'],
                acct['server_id'], acct['updated_at'][:19],
            ))

    def _on_account_select(self, _event=None):
        pass

    def _load_selected_account(self):
        sel = self.acct_tree.selection()
        if not sel:
            messagebox.showinfo('提示', '請先選擇一個帳號。')
            return
        vals = self.acct_tree.item(sel[0], 'values')
        uid, role_id = vals[1], vals[2]
        self.current_uid.set(uid)
        self.current_role_id.set(role_id)
        self._load_pulls()
        self._refresh_summary()
        self._log(f'已切換至帳號 UID={uid}')

    def _delete_selected_account(self):
        sel = self.acct_tree.selection()
        if not sel:
            return
        vals = self.acct_tree.item(sel[0], 'values')
        uid, role_id = vals[1], vals[2]
        if messagebox.askyesno('確認', f'確定要刪除帳號 {vals[0]} 及其所有抽卡紀錄？'):
            self.repo.delete_account(uid, role_id)
            self._refresh_account_list()
            self._current_pulls = []
            self._apply_filter()

    # ── 資料刷新 ────────────────────────────────────────────────────────────

    def _load_pulls(self):
        uid     = self.current_uid.get()
        role_id = self.current_role_id.get()
        self._current_pulls = self.repo.get_pulls(uid, role_id)
        self._apply_filter()
        self._refresh_pool_view()

    def _apply_filter(self):
        keyword  = self.search_var.get().lower()
        rarity   = self.rarity_var.get()
        pool_lbl = self.filter_pool_var.get()

        rarity_num = None
        if rarity and rarity != '全部':
            rarity_num = int(rarity[0])

        pool_key = None
        if pool_lbl and pool_lbl != '全部':
            pool_key = next((k for k, v in POOL_LABELS.items() if v == pool_lbl), None)

        filtered = self._current_pulls
        if keyword:
            filtered = [r for r in filtered if keyword in r.get('item_name', '').lower()]
        if rarity_num:
            filtered = [r for r in filtered if r.get('rarity') == rarity_num]
        if pool_key:
            filtered = [r for r in filtered if r.get('pool_type') == pool_key]

        self.rec_tree.delete(*self.rec_tree.get_children())
        for r in reversed(filtered):
            tag = f"r{r.get('rarity', 0)}"
            self.rec_tree.insert('', 'end', tags=(tag,), values=(
                r.get('draw_time', '')[:19],
                POOL_LABELS.get(r.get('pool_type', ''), r.get('pool_type', '')),
                r.get('item_name', ''),
                f"{r.get('rarity', '')}★",
                'UP' if r.get('is_up') else '',
            ))
        self.rec_tree.tag_configure('r6', foreground='#c8a200')
        self.rec_tree.tag_configure('r5', foreground='#a64ca6')
        self.rec_count_label.config(text=f'共 {len(filtered)} 筆')

    def _refresh_summary(self):
        uid     = self.current_uid.get()
        role_id = self.current_role_id.get()
        pulls   = self.repo.get_pulls(uid, role_id) if uid else self._current_pulls

        self.summary_text.config(state='normal')
        self.summary_text.delete('1.0', 'end')

        if not pulls:
            self.summary_text.insert('end', '（尚無資料，請先同步。）')
            self.summary_text.config(state='disabled')
            return

        all_stats = self.stats.analyze_all_pools(pulls)
        lines = [f'帳號：UID={uid}  Role={role_id}', '=' * 50]
        for pt, s in all_stats.items():
            label = POOL_LABELS.get(pt, pt)
            lines.append(f'\n【{label}】')
            lines.append(f'  總抽數：{s["total"]}')
            lines.append(f'  6★：{s["six_star_count"]} 次  '
                         f'平均：{s["avg_pulls_per_6star"] or "N/A"} 抽/次')
            lines.append(f'  目前墊抽：{s["pity_count"]} / {s["hard_pity"]}  '
                         f'({s["pity_progress_pct"]}%)')
            if s['last_6star']:
                lines.append(f'  最近 6★：{s["last_6star"]["item_name"]}  '
                             f'({s["last_6star"]["draw_time"][:10]})')
            if s['up_6star_rate_pct'] is not None:
                lines.append(f'  UP 命中率：{s["up_6star_rate_pct"]}%  ({s["up_6star_hits"]} 次)')

        self.summary_text.insert('end', '\n'.join(lines))
        self.summary_text.config(state='disabled')

    def _refresh_pool_view(self):
        pool_type = self.pool_var.get()
        pulls = [r for r in self._current_pulls
                 if pool_type == 'all' or r.get('pool_type') == pool_type]
        s = self.stats.analyze(pulls, pool_type if pool_type != 'all' else None)

        self.pool_text.config(state='normal')
        self.pool_text.delete('1.0', 'end')

        label = POOL_LABELS.get(pool_type, pool_type)
        lines = [f'【{label}】出貨歷史', '-' * 40]
        for i, rec in enumerate(s['six_star_history'], 1):
            up_tag = ' [UP]' if rec.get('is_up') else ''
            lines.append(f'  #{i:3d}  {rec["item_name"]}{up_tag}  '
                         f'{rec["draw_time"][:10]}  ({rec["pulls_to_get"]} 抽)')

        self.pool_text.insert('end', '\n'.join(lines))
        self.pool_text.config(state='disabled')

    # ── 匯出 ────────────────────────────────────────────────────────────────

    def _export_csv(self):
        if not self._current_pulls:
            messagebox.showinfo('提示', '尚無資料可匯出。')
            return
        path = self.exports.export_csv(self._current_pulls)
        messagebox.showinfo('完成', f'CSV 已匯出至：\n{path}')

    def _export_json(self):
        if not self._current_pulls:
            messagebox.showinfo('提示', '尚無資料可匯出。')
            return
        path = self.exports.export_json(self._current_pulls)
        messagebox.showinfo('完成', f'JSON 已匯出至：\n{path}')

    # ── 日誌顯示 ────────────────────────────────────────────────────────────

    def _log(self, msg: str):
        def _append():
            self.log_text.config(state='normal')
            self.log_text.insert('end', msg + '\n')
            self.log_text.see('end')
            self.log_text.config(state='disabled')
        self.root.after(0, _append)

    # ── 啟動 ────────────────────────────────────────────────────────────────

    def run(self):
        self.root.mainloop()
