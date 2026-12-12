//! Quota samples per provider and window. Fed by chat `RateLimit` events (Observed) and by kernel `Quota`
//! records (Observed or Estimated, as the kernel labels them). `usage_get` returns the newest sample per
//! provider and window, so the UI can always say where a number came from.

use longhaul_core::{Ms, ProviderKind, QuotaSample};
use std::collections::HashMap;
use std::sync::Mutex;

/// Newest quota sample per (provider, window).
#[derive(Debug, Default)]
pub struct UsageStore {
    latest: Mutex<HashMap<(ProviderKind, String), QuotaSample>>,
}

impl UsageStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps `sample` unless a newer one for the same provider and window is already stored.
    pub fn record(&self, sample: QuotaSample) {
        let mut map = self.latest.lock().unwrap_or_else(|p| p.into_inner());
        let key = (sample.provider, sample.window.clone());
        match map.get(&key) {
            Some(existing) if existing.at > sample.at => {}
            _ => {
                map.insert(key, sample);
            }
        }
    }

    /// The newest sample per provider and window, sorted by provider then window.
    pub fn snapshot(&self) -> Vec<QuotaSample> {
        let map = self.latest.lock().unwrap_or_else(|p| p.into_inner());
        let mut out: Vec<QuotaSample> = map.values().cloned().collect();
        out.sort_by(|a, b| provider_rank(a.provider).cmp(&provider_rank(b.provider)).then_with(|| a.window.cmp(&b.window)));
        out
    }
}

fn provider_rank(p: ProviderKind) -> u8 {
    match p {
        ProviderKind::Claude => 0,
        ProviderKind::Codex => 1,
        ProviderKind::Mock => 2,
    }
}

/// Epoch milliseconds now.
pub fn now_ms() -> Ms {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as Ms)
        .unwrap_or(0)
}
