"""
RecordParser
把 API 回傳的原始 dict 轉換成統一的內部格式。
"""

import json
from datetime import datetime
from typing import Optional
from src.utils.logger import get_logger

logger = get_logger(__name__)

RARITY_MAP = {
    'RARITY_6': 6, 'RARITY_5': 5, 'RARITY_4': 4, 'RARITY_3': 3,
    '6': 6, '5': 5, '4': 4, '3': 3,
    6: 6, 5: 5, 4: 4, 3: 3,
}

POOL_ALIAS = {
    'LIMITED_CHAR':   'character_up',
    'NORMAL_CHAR':    'character_standard',
    'LIMITED_EQUIP':  'weapon_up',
    'NORMAL_EQUIP':   'weapon_standard',
    'NEWCOMER':       'beginner',
}


def _parse_time(raw: str) -> str:
    """嘗試解析各種時間格式，統一回傳 ISO 8601 字串。"""
    if not raw:
        return ''
    for fmt in ('%Y-%m-%d %H:%M:%S', '%Y/%m/%d %H:%M:%S', '%Y-%m-%dT%H:%M:%S', '%Y-%m-%dT%H:%M:%S%z'):
        try:
            dt = datetime.strptime(raw, fmt)
            return dt.isoformat()
        except ValueError:
            continue
    return raw


def parse_record(raw: dict, uid: str = '', role_id: str = '', server_id: str = '', pool_type: str = '') -> Optional[dict]:
    """
    將單筆 API 原始資料轉換為標準格式。

    標準格式：
    {
        "uid":        玩家 UID,
        "role_id":    角色(帳號) ID,
        "server_id":  伺服器,
        "pool_type":  character_up / character_standard / weapon_up / weapon_standard / beginner,
        "record_id":  紀錄唯一值,
        "item_id":    物品 ID,
        "item_name":  物品名稱,
        "rarity":     星級 (int),
        "is_up":      是否為 UP 角色 (bool),
        "draw_time":  抽卡時間 ISO 8601,
        "seq_id":     分頁序號,
        "raw_json":   原始 JSON 字串,
    }
    """
    if not raw:
        return None

    try:
        # 嘗試各種可能的欄位名稱
        record_id = str(raw.get('recordId') or raw.get('record_id') or raw.get('id') or '')
        item_id   = str(raw.get('itemId')   or raw.get('item_id')   or raw.get('charId') or '')
        item_name = str(raw.get('itemName') or raw.get('item_name') or raw.get('name') or '')
        seq_id    = str(raw.get('seqId')    or raw.get('seq_id')    or '')
        is_up     = bool(raw.get('isUp')    or raw.get('is_up')     or False)

        rarity_raw = raw.get('rarity') or raw.get('rarityId') or raw.get('quality') or 0
        rarity = RARITY_MAP.get(rarity_raw, int(rarity_raw) if str(rarity_raw).isdigit() else 0)

        draw_time_raw = (raw.get('drawTime') or raw.get('draw_time') or raw.get('ts') or raw.get('time') or '')
        draw_time = _parse_time(str(draw_time_raw))

        pool_raw = raw.get('gachaPoolId') or raw.get('pool_type') or pool_type
        pool_normalized = POOL_ALIAS.get(pool_raw, pool_raw or pool_type)

        return {
            'uid':       uid or str(raw.get('uid', '')),
            'role_id':   role_id or str(raw.get('roleId') or raw.get('role_id', '')),
            'server_id': server_id or str(raw.get('serverId') or raw.get('server_id', '')),
            'pool_type': pool_normalized,
            'record_id': record_id,
            'item_id':   item_id,
            'item_name': item_name,
            'rarity':    rarity,
            'is_up':     is_up,
            'draw_time': draw_time,
            'seq_id':    seq_id,
            'raw_json':  json.dumps(raw, ensure_ascii=False),
        }
    except Exception as e:
        logger.warning('parse_record failed: %s  raw=%s', e, raw)
        return None


def parse_records(raw_list: list[dict], uid: str = '', role_id: str = '',
                  server_id: str = '', pool_type: str = '') -> list[dict]:
    """批次解析紀錄列表，過濾掉解析失敗的項目。"""
    result = []
    for raw in raw_list:
        parsed = parse_record(raw, uid, role_id, server_id, pool_type)
        if parsed:
            result.append(parsed)
    return result
