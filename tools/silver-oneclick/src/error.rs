//! 分段錯誤。訊息已遮蔽（不含任何敏感值），並對應一個離開碼，
//! 讓呼叫端（Go）能把「卡在哪一階段」原樣呈現給主人，便於第一次實跑時定位。

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// 本機來源定位／讀取
    Local,
    /// 官方登入握手
    Login,
    /// 逐卡池換取讀取授權
    PoolGrant,
    /// 組裝完整字串
    Assemble,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Local => "本機來源",
            Stage::Login => "官方登入握手",
            Stage::PoolGrant => "逐池授權換取",
            Stage::Assemble => "字串組裝",
        }
    }
}

/// 離開碼約定（Go 端依此判讀，不解析訊息文字）：
///   0 成功
///   2 本機來源缺失或無法讀取
///   3 官方認證規格尚未填入（需 beta1.ps1 規格）
///   4 官方認證執行失敗（已填規格後的線上錯誤）
///   5 字串組裝失敗
///   1 其他
#[derive(Debug, Clone)]
pub struct StageError {
    pub stage: Stage,
    pub code: u8,
    pub msg: String,
}

impl StageError {
    pub fn new(stage: Stage, code: u8, msg: impl Into<String>) -> Self {
        StageError { stage, code, msg: msg.into() }
    }
    pub fn local(msg: impl Into<String>) -> Self {
        StageError::new(Stage::Local, 2, msg)
    }
    /// 需要 beta1.ps1 規格才能實作的部分。
    pub fn spec_needed(stage: Stage, msg: impl Into<String>) -> Self {
        StageError::new(stage, 3, msg)
    }
    pub fn login_failed(msg: impl Into<String>) -> Self {
        StageError::new(Stage::Login, 4, msg)
    }
    pub fn pool_failed(msg: impl Into<String>) -> Self {
        StageError::new(Stage::PoolGrant, 4, msg)
    }
    pub fn assemble(msg: impl Into<String>) -> Self {
        StageError::new(Stage::Assemble, 5, msg)
    }
}

impl fmt::Display for StageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.stage.label(), self.msg)
    }
}

impl std::error::Error for StageError {}
