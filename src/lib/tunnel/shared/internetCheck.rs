//! Port dari 9router `src/lib/tunnel/shared/internetCheck.js` (1:1).

use std::net::TcpStream;
use std::time::Duration;

const INTERNET_CHECK_HOST: &str = "1.1.1.1";
const INTERNET_CHECK_PORT: u16 = 443;
const INTERNET_CHECK_TIMEOUT_MS: u64 = 3000;

/// `checkInternet()`: TCP connect ke 1.1.1.1:443 dengan timeout 3s.
pub fn check_internet() -> bool {
    let addr = match std::net::ToSocketAddrs::to_socket_addrs(&(INTERNET_CHECK_HOST, INTERNET_CHECK_PORT)) {
        Ok(mut it) => match it.next() {
            Some(a) => a,
            None => return false,
        },
        Err(_) => return false,
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(INTERNET_CHECK_TIMEOUT_MS)).is_ok()
}

/// Async wrapper (dipakai jalur async manager/watchdog).
pub async fn check_internet_async() -> bool {
    let host = INTERNET_CHECK_HOST.to_string();
    let port = INTERNET_CHECK_PORT;
    tokio::task::spawn_blocking(move || {
        let addr = match std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), port)) {
            Ok(mut it) => match it.next() {
                Some(a) => a,
                None => return false,
            },
            Err(_) => return false,
        };
        TcpStream::connect_timeout(&addr, Duration::from_millis(INTERNET_CHECK_TIMEOUT_MS)).is_ok()
    })
    .await
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_internet_returns_bool_without_panic() {
        // Nilai tergantung jaringan sandbox; kontraknya hanya tidak panic
        // dan mengembalikan bool dalam timeout yang wajar.
        let _ = check_internet();
    }
}
