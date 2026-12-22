"""
StatisticsEngine：統計分析與保底計算。
保底規則從 config/pity_rules.json 讀取，不硬寫死。
"""

import json
import os
from typing import Optional
from src.utils.logger import get_logger

logger = get_logger(__name__)

CONFIG_PATH = os.path.join(os.path.dirname(__file__), '..', '..', 'config', 'pity_rules.json')

_DEFAULT_RULES = {
    'character_up':       {'hard_pity': 80, 'soft_pity_start': 65, 'up_rule': 'lose_then_guaranteed'},
    'character_standard': {'hard_pity': 80, 'soft_pity_start': 65, 'up_rule': 'independent'},
    'weapon_up':          {'hard_pity': 70, 'soft_pity_start': 55, 'up_rule': 'independent'},
    'weapon_standard':    {'hard_pity': 70, 'soft_pity_start': 55, 'up_rule': 'independent'},
    'beginner':           {'hard_pity': 50, 'soft_pity_start': 40, 'up_rule': 'independent'},
}


def _load_rules() -> dict:
    try:
        with open(CONFIG_PATH, encoding='utf-8') as f:
            raw = json.load(f)
        # 展開 key（config 用 character / weapon / beginner 對應多個 pool_type）
        rules = {}
        for k, v in raw.items():
            if k == 'character':
                rules['character_up'] = v
                rules['character_standard'] = v
            elif k == 'weapon':
                rules['weapon_up'] = v
                rules['weapon_standard'] = v
            else:
                rules[k] = v
        return rules
    except Exception as e:
        logger.warning('Failed to load pity rules: %s, using defaults.', e)
        return _DEFAULT_RULES


class StatisticsEngine:
    def __init__(self):
        self.rules = _load_rules()

    def analyze(self, pulls: list[dict], pool_type: str = None) -> dict:
        """
        對一批抽卡紀錄做完整統計分析。

        :param pulls:     已按 draw_time ASC 排序的紀錄列表
        :param pool_type: 若不指定則合併所有池分析
        :return:          統計結果 dict
        """
        if pool_type:
            pulls = [p for p in pulls if p['pool_type'] == pool_type]

        if not pulls:
            return self._empty_stats(pool_type)

        total = len(pulls)
        rarity_count = {3: 0, 4: 0, 5: 0, 6: 0}
        for p in pulls:
            rarity_count[p.get('rarity', 0)] = rarity_count.get(p.get('rarity', 0), 0) + 1

        six_star_records = [p for p in pulls if p.get('rarity') == 6]
        six_star_count = len(six_star_records)

        # 平均出 6★ 抽數
        if six_star_count > 0:
            avg_pulls_per_6star = round(total / six_star_count, 2)
        else:
            avg_pulls_per_6star = None

        # 目前墊抽數（距上次 6★ 之後）
        pity_count = 0
        for p in reversed(pulls):
            if p.get('rarity') == 6:
                break
            pity_count += 1

        # 最近一次 6★
        last_6star = six_star_records[-1] if six_star_records else None

        # 歷史 6★ 間隔
        six_star_intervals = self._calc_6star_intervals(pulls)

        # 保底資訊
        rule = self.rules.get(pool_type, {}) if pool_type else {}
        hard_pity = rule.get('hard_pity', 80)
        pity_progress_pct = round(pity_count / hard_pity * 100, 1) if hard_pity else 0

        # UP 命中統計（僅限 6★）
        up_hits = sum(1 for p in six_star_records if p.get('is_up'))
        up_rate = round(up_hits / six_star_count * 100, 1) if six_star_count else None

        return {
            'pool_type':           pool_type or 'all',
            'total':               total,
            'rarity_count':        rarity_count,
            'six_star_count':      six_star_count,
            'avg_pulls_per_6star': avg_pulls_per_6star,
            'pity_count':          pity_count,
            'hard_pity':           hard_pity,
            'pity_progress_pct':   pity_progress_pct,
            'last_6star':          last_6star,
            'six_star_history':    six_star_intervals,
            'up_6star_hits':       up_hits,
            'up_6star_rate_pct':   up_rate,
        }

    def analyze_all_pools(self, pulls: list[dict]) -> dict:
        """對每個池分別計算，再算總計。"""
        pool_types = sorted({p['pool_type'] for p in pulls})
        result = {}
        for pt in pool_types:
            result[pt] = self.analyze(pulls, pt)
        result['all'] = self.analyze(pulls, None)
        return result

    @staticmethod
    def _calc_6star_intervals(pulls: list[dict]) -> list[dict]:
        """計算每次 6★ 之間的間隔抽數。"""
        intervals = []
        count_since_last = 0
        for p in pulls:
            count_since_last += 1
            if p.get('rarity') == 6:
                intervals.append({
                    'item_name': p.get('item_name', ''),
                    'draw_time': p.get('draw_time', ''),
                    'pulls_to_get': count_since_last,
                    'is_up': p.get('is_up', False),
                })
                count_since_last = 0
        return intervals

    @staticmethod
    def _empty_stats(pool_type: Optional[str]) -> dict:
        return {
            'pool_type':           pool_type or 'all',
            'total':               0,
            'rarity_count':        {3: 0, 4: 0, 5: 0, 6: 0},
            'six_star_count':      0,
            'avg_pulls_per_6star': None,
            'pity_count':          0,
            'hard_pity':           80,
            'pity_progress_pct':   0,
            'last_6star':          None,
            'six_star_history':    [],
            'up_6star_hits':       0,
            'up_6star_rate_pct':   None,
        }
