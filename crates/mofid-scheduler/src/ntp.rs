use chrono::Utc;
use mofid_core::NtpSyncResult;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tokio::time::timeout;

const NTP_UNIX_EPOCH_DIFF_SECS: u64 = 2_208_988_800;

pub struct NtpClient;

impl NtpClient {
    /// Queries an NTP server (RFC 4330/5905) over UDP:123 and computes local clock offset in ms.
    pub async fn sync(server: &str) -> NtpSyncResult {
        let target = if server.contains(':') {
            server.to_string()
        } else {
            format!("{server}:123")
        };

        match Self::try_query(&target).await {
            Ok((offset_ms, rtt_ms)) => NtpSyncResult {
                server: target,
                offset_ms,
                rtt_ms,
                synced: true,
                synced_at: Utc::now(),
                detail: format!("همگام‌سازی موفق (اختلاف {offset_ms:+}ms · تاخیر {rtt_ms}ms)"),
            },
            Err(err) => NtpSyncResult {
                server: target,
                offset_ms: 0,
                rtt_ms: 0,
                synced: false,
                synced_at: Utc::now(),
                detail: format!("ساعت محلی سیستم فعال است (NTP در دسترس نیست: {err})"),
            },
        }
    }

    async fn try_query(addr: &str) -> Result<(i64, u64), String> {
        let socket = UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| e.to_string())?;
        timeout(Duration::from_secs(2), socket.connect(addr))
            .await
            .map_err(|_| "مهلت اتصال به پایان رسید".to_string())?
            .map_err(|e| e.to_string())?;

        let mut req = [0u8; 48];
        req[0] = 0b00_100_011; // LI=0, VN=4, Mode=3 (Client)

        let t1_ms = unix_now_ms();
        socket.send(&req).await.map_err(|e| e.to_string())?;

        let mut resp = [0u8; 48];
        let n = timeout(Duration::from_secs(2), socket.recv(&mut resp))
            .await
            .map_err(|_| "مهلت دریافت پاسخ به پایان رسید".to_string())?
            .map_err(|e| e.to_string())?;
        let t4_ms = unix_now_ms();

        if n < 48 {
            return Err("پاسخ NTP ناقص است".into());
        }

        let t2_ms = parse_ntp_timestamp_ms(&resp[32..40]);
        let t3_ms = parse_ntp_timestamp_ms(&resp[40..48]);
        let rtt_ms = (t4_ms - t1_ms).saturating_sub(t3_ms - t2_ms).max(0) as u64;
        let offset_ms = ((t2_ms - t1_ms) + (t3_ms - t4_ms)) / 2;

        Ok((offset_ms, rtt_ms))
    }
}

fn unix_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn parse_ntp_timestamp_ms(bytes: &[u8]) -> i64 {
    let secs = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as u64;
    let frac = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as u64;
    let unix_secs = secs.saturating_sub(NTP_UNIX_EPOCH_DIFF_SECS);
    let ms = (frac * 1000) >> 32;
    (unix_secs * 1000 + ms) as i64
}
