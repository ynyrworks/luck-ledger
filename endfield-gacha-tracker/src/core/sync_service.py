"""
SyncService：協調 API 抓取 → 解析 → 存庫的完整同步流程。
"""

from typing import Callable, Optional
from src.api.endfield_client import (
    EndfieldApiClient, ALL_POOL_TYPES,
    AuthkeyExpiredError, TooFrequentError, ApiError,
)
from src.core.parser import parse_records
from src.db.repository import Repository
from src.utils.logger import get_logger
from src.utils.security import mask_token

logger = get_logger(__name__)


class SyncService:
    def __init__(self, repository: Repository):
        self.repo = repository

    def full_sync(
        self,
        token: str,
        uid: str,
        role_id: str,
        server_id: str = '',
        account_name: str = '',
        pool_types: list[str] = None,
        progress_cb: Optional[Callable[[str], None]] = None,
    ) -> dict:
        """
        全量同步：抓所有池的全部歷史資料。
        :return: { pool_type: inserted_count }（-1 表示失敗）
        """
        pool_types = pool_types or ALL_POOL_TYPES
        client = EndfieldApiClient(token, uid, server_id)

        self.repo.upsert_account(
            account_name or f'帳號_{uid or "unknown"}',
            uid, role_id, server_id, mask_token(token),
        )

        result = {}
        for pt in pool_types:
            self._notify(progress_cb, f'[全量] 同步池：{pt}')
            try:
                raw_list = client.fetch_all(pt, notify=progress_cb)
                records = parse_records(raw_list, uid, role_id, server_id, pt)
                inserted = self.repo.insert_pulls(records)
                result[pt] = inserted
                self._notify(progress_cb, f'[全量] {pt} 完成，新增 {inserted} 筆')
            except AuthkeyExpiredError as e:
                self._notify(progress_cb, f'[全量] {pt} ❌ authKey 已過期：{e}')
                result[pt] = -1
                break  # 同一個 token，繼續下去也沒意義
            except TooFrequentError:
                self._notify(progress_cb, f'[全量] {pt} ❌ 請求過於頻繁，已達重試上限')
                result[pt] = -1
            except ApiError as e:
                self._notify(progress_cb, f'[全量] {pt} ❌ API 錯誤：{e}')
                result[pt] = -1
            except Exception as e:
                logger.error('full_sync [%s] unexpected error: %s', pt, e)
                self._notify(progress_cb, f'[全量] {pt} ❌ 未預期錯誤：{e}')
                result[pt] = -1

        return result

    def incremental_sync(
        self,
        token: str,
        uid: str,
        role_id: str,
        server_id: str = '',
        pool_types: list[str] = None,
        progress_cb: Optional[Callable[[str], None]] = None,
    ) -> dict:
        """
        增量同步：只抓比資料庫最新紀錄更新的資料。
        """
        pool_types = pool_types or ALL_POOL_TYPES
        client = EndfieldApiClient(token, uid, server_id)

        result = {}
        for pt in pool_types:
            last_id = self.repo.get_latest_end_id(uid, role_id, pt)
            self._notify(progress_cb, f'[增量] 池：{pt}，最新 end_id={last_id}')
            try:
                if last_id:
                    raw_list = client.fetch_incremental(pt, last_id, notify=progress_cb)
                else:
                    raw_list = client.fetch_all(pt, notify=progress_cb)
                records = parse_records(raw_list, uid, role_id, server_id, pt)
                inserted = self.repo.insert_pulls(records)
                result[pt] = inserted
                self._notify(progress_cb, f'[增量] {pt} 完成，新增 {inserted} 筆')
            except AuthkeyExpiredError as e:
                self._notify(progress_cb, f'[增量] {pt} ❌ authKey 已過期：{e}')
                result[pt] = -1
                break
            except TooFrequentError:
                self._notify(progress_cb, f'[增量] {pt} ❌ 請求過於頻繁')
                result[pt] = -1
            except Exception as e:
                logger.error('incremental_sync [%s] failed: %s', pt, e)
                self._notify(progress_cb, f'[增量] {pt} ❌ 錯誤：{e}')
                result[pt] = -1

        return result

    @staticmethod
    def _notify(cb: Optional[Callable], msg: str):
        logger.info(msg)
        if cb:
            cb(msg)
