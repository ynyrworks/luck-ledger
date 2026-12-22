//! 共用 HTTP：不經系統代理、逾時 20 秒、最多 5 次指數退避重試、錯誤遮蔽機敏字串。

use std::time::Duration;

pub const MAX_ATTEMPTS: u32 = 5;
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq)]
pub enum HttpError {
    /// 不應重試（例如 token 過期、確定的業務錯誤）
    Permanent(String),
    /// 可重試（網路錯誤、5xx、429、其他 API 錯誤）
    Retry(String),
    TooFrequent,
    Cancelled,
}

impl HttpError {
    pub fn message(&self) -> String {
        match self {
            HttpError::Permanent(s) | HttpError::Retry(s) => s.clone(),
            HttpError::TooFrequent => "請求過於頻繁".into(),
            HttpError::Cancelled => "已取消".into(),
        }
    }
}

pub fn client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .build()
        .expect("建立 HTTP 用戶端")
}

/// 不跟隨轉址、不帶 Cookie、不用代理（白銀之城直讀與圖片下載用）。
pub fn strict_client(timeout: Duration) -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .expect("建立 HTTP 用戶端")
}

/// 第 attempt 次失敗（1 起算）後的等待：0.2s 起倍增，上限 5s。
pub fn backoff_delay(attempt: u32) -> Duration {
    let mut d = 200u64;
    for _ in 1..attempt.max(1) {
        d *= 2;
        if d >= 5000 {
            return Duration::from_millis(5000);
        }
    }
    Duration::from_millis(d.min(5000))
}

/// 把訊息中的機敏字串（原文與 URL 編碼形式）換成 ***。
pub fn redact(s: &str, secrets: &[&str]) -> String {
    let mut out = s.to_string();
    for sec in secrets {
        if sec.is_empty() {
            continue;
        }
        out = out.replace(sec, "***");
        let q: String = url::form_urlencoded::byte_serialize(sec.as_bytes()).collect();
        out = out.replace(&q, "***");
        let p = percent_encoding::utf8_percent_encode(sec, percent_encoding::NON_ALPHANUMERIC).to_string();
        out = out.replace(&p, "***");
    }
    out
}

/// clean_reqwest_err 產生的連線層錯誤（無法連線、逾時、連線中斷），不是伺服器回應的錯誤。
pub fn is_transport_error(msg: &str) -> bool {
    msg.starts_with("請求 ") && msg.contains(" 失敗：")
}

/// reqwest 錯誤只留主機與原因，不帶完整網址。
pub fn clean_reqwest_err(e: &reqwest::Error, secrets: &[&str]) -> String {
    let host = e.url().and_then(|u| u.host_str().map(|h| h.to_string())).unwrap_or_default();
    let why = if e.is_timeout() {
        "逾時".to_string()
    } else if e.is_connect() {
        "無法連線".to_string()
    } else {
        let mut src: Option<&dyn std::error::Error> = std::error::Error::source(e);
        let mut last = String::from("連線錯誤");
        while let Some(s) = src {
            last = s.to_string();
            src = s.source();
        }
        last
    };
    redact(&format!("請求 {host} 失敗：{why}"), secrets)
}

pub trait Sleeper {
    /// 回傳 false 表示被取消
    fn sleep(&self, d: Duration) -> bool;
}

pub struct RealSleep<'a>(pub &'a dyn Fn() -> bool);
impl Sleeper for RealSleep<'_> {
    fn sleep(&self, d: Duration) -> bool {
        let end = std::time::Instant::now() + d;
        while std::time::Instant::now() < end {
            if (self.0)() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50).min(end - std::time::Instant::now()));
        }
        !(self.0)()
    }
}

/// 送出請求並依 classify 判斷；可重試的錯誤依退避重試。成功回傳 (狀態, 本文)。
pub fn do_request(
    client: &reqwest::blocking::Client,
    build: &dyn Fn(&reqwest::blocking::Client) -> reqwest::blocking::RequestBuilder,
    classify: &dyn Fn(u16, &[u8]) -> Result<(), HttpError>,
    secrets: &[&str],
    sleeper: &dyn Sleeper,
) -> Result<(u16, Vec<u8>), HttpError> {
    let mut last = HttpError::Retry("未送出".into());
    for attempt in 1..=MAX_ATTEMPTS {
        let res = (|| {
            let resp = build(client).send().map_err(|e| HttpError::Retry(clean_reqwest_err(&e, secrets)))?;
            let status = resp.status().as_u16();
            let body = resp.bytes().map_err(|e| HttpError::Retry(clean_reqwest_err(&e, secrets)))?.to_vec();
            if status == 429 {
                return Err(HttpError::TooFrequent);
            }
            match classify(status, &body) {
                Ok(()) => Ok((status, body)),
                Err(HttpError::Permanent(m)) => Err(HttpError::Permanent(redact(&m, secrets))),
                Err(HttpError::Retry(m)) => Err(HttpError::Retry(redact(&m, secrets))),
                Err(e) => Err(e),
            }
        })();
        match res {
            Ok(v) => return Ok(v),
            Err(e @ HttpError::Permanent(_)) | Err(e @ HttpError::Cancelled) => return Err(e),
            Err(e) => last = e,
        }
        if attempt < MAX_ATTEMPTS && !sleeper.sleep(backoff_delay(attempt)) {
            return Err(HttpError::Cancelled);
        }
    }
    Err(last)
}

#[cfg(test)]
pub mod testserver {
    //! 測試用本機 HTTP 伺服器（只綁 127.0.0.1，依序回應）。
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug, Default)]
    pub struct Req {
        pub method: String,
        pub path: String,
        pub headers: Vec<(String, String)>,
        pub body: String,
    }

    pub struct Server {
        pub base: String,
        pub requests: Arc<Mutex<Vec<Req>>>,
    }

    /// handler 依請求回傳 (狀態, 額外標頭, 本文)。
    pub fn start(handler: impl Fn(&Req) -> (u16, Vec<(String, String)>, String) + Send + 'static) -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(vec![]));
        let rq = requests.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                if r.read_line(&mut line).is_err() || line.is_empty() {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let mut req = Req { method: parts.next().unwrap_or("").into(), path: parts.next().unwrap_or("").into(), ..Default::default() };
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap_or(0);
                    let h = h.trim_end().to_string();
                    if h.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            len = v.trim().parse().unwrap_or(0);
                        }
                        req.headers.push((k.trim().to_lowercase(), v.trim().to_string()));
                    }
                }
                let mut body = vec![0; len];
                let _ = r.read_exact(&mut body);
                req.body = String::from_utf8_lossy(&body).into_owned();
                let (status, hdrs, resp) = handler(&req);
                rq.lock().unwrap().push(req);
                let mut out = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n", resp.len());
                for (k, v) in hdrs {
                    out.push_str(&format!("{k}: {v}\r\n"));
                }
                out.push_str("\r\n");
                out.push_str(&resp);
                let _ = s.write_all(out.as_bytes());
            }
        });
        Server { base, requests }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoSleep;
    impl Sleeper for NoSleep {
        fn sleep(&self, _: Duration) -> bool {
            true
        }
    }

    #[test]
    fn transport_errors() {
        assert!(is_transport_error("請求 x.example 失敗：無法連線"));
        assert!(!is_transport_error("抽卡紀錄網址已過期"));
        assert!(!is_transport_error("伺服器回應錯誤（HTTP 503）"));
    }

    #[test]
    fn backoff() {
        assert_eq!(backoff_delay(1), Duration::from_millis(200));
        assert_eq!(backoff_delay(2), Duration::from_millis(400));
        assert_eq!(backoff_delay(9), Duration::from_millis(5000));
    }

    #[test]
    fn redaction() {
        let s = redact("a/b+c= and a%2Fb%2Bc%3D", &["a/b+c="]);
        assert!(!s.contains("a/b+c=") && !s.contains("a%2Fb%2Bc%3D"), "{s}");
    }

    #[test]
    fn retries_then_permanent() {
        let n = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let n2 = n.clone();
        let srv = testserver::start(move |_| {
            let k = n2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if k < 2 { (500, vec![], "{}".into()) } else { (200, vec![], "{\"code\":0}".into()) }
        });
        let c = client();
        let url = format!("{}/x?token=SECRET", srv.base);
        let (st, body) = do_request(&c, &|c| c.get(&url), &|s, _| if s >= 500 { Err(HttpError::Retry(format!("HTTP {s}"))) } else { Ok(()) }, &["SECRET"], &NoSleep).unwrap();
        assert_eq!(st, 200);
        assert_eq!(body, b"{\"code\":0}");
        assert_eq!(n.load(std::sync::atomic::Ordering::SeqCst), 3);
        let e = do_request(&c, &|c| c.get(&url), &|_, _| Err(HttpError::Permanent("bad SECRET".into())), &["SECRET"], &NoSleep).unwrap_err();
        assert_eq!(e, HttpError::Permanent("bad ***".into()));
    }
}
