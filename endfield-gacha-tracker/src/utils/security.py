import re

def mask_token(token: str) -> str:
    """只顯示 token 前 8 碼，其餘遮罩。"""
    if not token:
        return ''
    visible = min(8, len(token))
    return token[:visible] + '*' * (len(token) - visible)

def extract_token_from_url(url: str) -> dict:
    """
    從抽卡紀錄 URL 中解析出所需參數。
    終末地 URL 格式（社群已知）：
    https://enf-gs.hypergryph.com/aki/gacha/index.html?#/...?authKey=xxx&...
    或帶有 authkey / token 參數的各種形式。
    """
    result = {
        'token': None,
        'server_id': None,
        'uid': None,
        'raw_url': url.strip(),
    }

    # 嘗試解析 authKey / authkey / token 參數
    patterns = [
        r'[?&#]authKey=([^&#\s]+)',
        r'[?&#]authkey=([^&#\s]+)',
        r'[?&#]token=([^&#\s]+)',
    ]
    for pattern in patterns:
        m = re.search(pattern, url, re.IGNORECASE)
        if m:
            result['token'] = m.group(1)
            break

    # 嘗試解析 uid
    m = re.search(r'[?&#]uid=([^&#\s]+)', url, re.IGNORECASE)
    if m:
        result['uid'] = m.group(1)

    # 嘗試解析 server_id / serverId
    m = re.search(r'[?&#](?:serverId|server_id)=([^&#\s]+)', url, re.IGNORECASE)
    if m:
        result['server_id'] = m.group(1)

    return result

def sanitize_for_log(text: str) -> str:
    """移除 log 中可能出現的敏感資訊（token 完整值）。"""
    return re.sub(r'(authKey|authkey|token)=[^&#\s]{16,}', r'\1=***REDACTED***', text, flags=re.IGNORECASE)
