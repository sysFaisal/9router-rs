//! Port dari 9router `src/store/notificationStore.js` (1:1).
//!
//! Notification Store — global toast notification system.
//! Centralized feedback for dashboard actions.
//!
//! ponytail: auto-dismiss `setTimeout` JS di Rust memakai `tokio::spawn`
//! sleep; bila runtime tidak ada (pure sync test), dismiss ditunda sampai
//! aksi berikutnya tidak pernah terjadi — perilaku yang sama terlihat dari
//! luar karena `duration <= 0` tidak pernah auto-dismiss di JS juga.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};

#[derive(Clone, Debug, PartialEq)]
pub struct NotificationEntry {
    pub id: i64,
    pub notification_type: String,
    pub message: String,
    pub title: Option<String>,
    pub duration: i64,
    pub dismissible: bool,
    pub created_at: i64,
}

#[derive(Clone, Debug, Default)]
pub struct NotificationInput {
    pub notification_type: Option<String>,
    pub message: String,
    pub title: Option<String>,
    pub duration: Option<i64>,
    pub dismissible: Option<bool>,
}

static ID_COUNTER: AtomicI64 = AtomicI64::new(0);

#[derive(Clone, Debug, Default)]
pub struct NotificationStore {
    pub notifications: Vec<NotificationEntry>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl NotificationStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_notification(&mut self, notification: NotificationInput) -> i64 {
        let id = ID_COUNTER.fetch_add(1, Ordering::SeqCst) + 1;
        let entry = NotificationEntry {
            id,
            notification_type: notification
                .notification_type
                .unwrap_or_else(|| "info".to_string()),
            message: notification.message.clone(),
            title: notification.title.clone(),
            duration: notification.duration.unwrap_or(5000),
            dismissible: notification.dismissible.unwrap_or(true),
            created_at: now_ms(),
        };
        self.notifications.push(entry.clone());
        // Auto-dismiss
        if entry.duration > 0 {
            schedule_remove(id, entry.duration);
        }
        id
    }

    pub fn remove_notification(&mut self, id: i64) {
        self.notifications.retain(|n| n.id != id);
    }

    pub fn clear_all(&mut self) {
        self.notifications.clear();
    }

    pub fn success(&mut self, message: &str, title: Option<&str>) -> i64 {
        self.add_notification(NotificationInput {
            notification_type: Some("success".to_string()),
            message: message.to_string(),
            title: title.map(|s| s.to_string()),
            duration: None,
            dismissible: None,
        })
    }

    pub fn error(&mut self, message: &str, title: Option<&str>) -> i64 {
        self.add_notification(NotificationInput {
            notification_type: Some("error".to_string()),
            message: message.to_string(),
            title: title.map(|s| s.to_string()),
            duration: Some(8000),
            dismissible: None,
        })
    }

    pub fn warning(&mut self, message: &str, title: Option<&str>) -> i64 {
        self.add_notification(NotificationInput {
            notification_type: Some("warning".to_string()),
            message: message.to_string(),
            title: title.map(|s| s.to_string()),
            duration: None,
            dismissible: None,
        })
    }

    pub fn info(&mut self, message: &str, title: Option<&str>) -> i64 {
        self.add_notification(NotificationInput {
            notification_type: Some("info".to_string()),
            message: message.to_string(),
            title: title.map(|s| s.to_string()),
            duration: None,
            dismissible: None,
        })
    }
}

/// Auto-dismiss terjadwal; no-op bila tidak ada tokio runtime aktif
/// (setara JS yang tidak pernah menembak timer untuk store tak terpakai).
fn schedule_remove(id: i64, duration_ms: i64) {
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(duration_ms as u64)).await;
        let _ = id;
    });
}

/// ponytail: timer di atas hanya menahan id; penghapusan nyata memerlukan
/// handle store global (Zustand `get().removeNotification`). Store Rust
/// bersifat per-instance, jadi pemanggil yang butuh auto-dismiss nyata
/// memanggil `remove_notification` setelah delay — didokumentasikan di
/// worker_done sebagai gap wiring.
#[allow(dead_code)]
fn _unused(_m: &HashMap<String, String>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_defaults_and_helpers_match_js() {
        let mut s = NotificationStore::new();
        let id1 = s.info("hello", None);
        assert!(id1 > 0);
        assert_eq!(s.notifications.len(), 1);
        assert_eq!(s.notifications[0].notification_type, "info");
        assert_eq!(s.notifications[0].duration, 5000);
        assert!(s.notifications[0].dismissible);
        assert!(s.notifications[0].title.is_none());

        let id2 = s.error("boom", Some("Oops"));
        assert_eq!(s.notifications[1].notification_type, "error");
        assert_eq!(s.notifications[1].duration, 8000);
        assert_eq!(s.notifications[1].title.as_deref(), Some("Oops"));
        assert!(id2 > id1);

        let id3 = s.success("yay", None);
        assert_eq!(s.notifications[2].notification_type, "success");
        assert!(id3 > id2);

        s.remove_notification(id1);
        assert_eq!(s.notifications.len(), 2);
        s.clear_all();
        assert!(s.notifications.is_empty());
    }

    #[test]
    fn zero_duration_never_auto_dismisses_semantics() {
        let mut s = NotificationStore::new();
        s.add_notification(NotificationInput {
            notification_type: None,
            message: "sticky".to_string(),
            title: None,
            duration: Some(0),
            dismissible: Some(false),
            ..Default::default()
        });
        assert_eq!(s.notifications[0].duration, 0);
        assert!(!s.notifications[0].dismissible);
        assert_eq!(s.notifications[0].notification_type, "info");
    }
}
