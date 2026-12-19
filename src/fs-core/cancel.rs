//! 进程内取消登记表：`cancel` 写入，枚举循环定期查询，任务结束后 `clear`。

use std::collections::HashSet;
use std::sync::Mutex;

use contracts::Cancellation;

#[derive(Default)]
pub struct CancelRegistry {
    cancelled: Mutex<HashSet<String>>,
}

impl Cancellation for CancelRegistry {
    fn cancel(&self, request_id: &str) {
        if let Ok(mut set) = self.cancelled.lock() {
            set.insert(request_id.to_string());
        }
    }

    fn is_cancelled(&self, request_id: &str) -> bool {
        self.cancelled
            .lock()
            .map(|set| set.contains(request_id))
            .unwrap_or(false)
    }

    fn clear(&self, request_id: &str) {
        if let Ok(mut set) = self.cancelled.lock() {
            set.remove(request_id);
        }
    }
}
