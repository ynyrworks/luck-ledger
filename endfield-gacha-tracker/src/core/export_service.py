"""
ExportService：匯出 CSV / JSON。
"""

import csv
import json
import os
from datetime import datetime
from src.utils.logger import get_logger

logger = get_logger(__name__)

EXPORT_DIR = os.path.join(os.path.dirname(__file__), '..', '..', 'exports')


class ExportService:
    def __init__(self, export_dir: str = EXPORT_DIR):
        os.makedirs(export_dir, exist_ok=True)
        self.export_dir = export_dir

    def export_csv(self, records: list[dict], filename: str = None) -> str:
        if not filename:
            filename = f'endfield_gacha_{datetime.now().strftime("%Y%m%d_%H%M%S")}.csv'
        path = os.path.join(self.export_dir, filename)
        if not records:
            logger.warning('export_csv: no records to export')
            return path

        fieldnames = ['uid', 'role_id', 'server_id', 'pool_type', 'record_id',
                      'item_id', 'item_name', 'rarity', 'is_up', 'draw_time', 'seq_id']
        with open(path, 'w', newline='', encoding='utf-8-sig') as f:
            writer = csv.DictWriter(f, fieldnames=fieldnames, extrasaction='ignore')
            writer.writeheader()
            writer.writerows(records)

        logger.info('CSV exported: %s (%d records)', path, len(records))
        return path

    def export_json(self, records: list[dict], filename: str = None) -> str:
        if not filename:
            filename = f'endfield_gacha_{datetime.now().strftime("%Y%m%d_%H%M%S")}.json'
        path = os.path.join(self.export_dir, filename)
        safe = [{k: v for k, v in r.items() if k != 'raw_json'} for r in records]
        with open(path, 'w', encoding='utf-8') as f:
            json.dump(safe, f, ensure_ascii=False, indent=2)
        logger.info('JSON exported: %s (%d records)', path, len(records))
        return path

    def export_summary_json(self, stats: dict, filename: str = None) -> str:
        if not filename:
            filename = f'endfield_summary_{datetime.now().strftime("%Y%m%d_%H%M%S")}.json'
        path = os.path.join(self.export_dir, filename)
        with open(path, 'w', encoding='utf-8') as f:
            json.dump(stats, f, ensure_ascii=False, indent=2)
        logger.info('Summary JSON exported: %s', path)
        return path
