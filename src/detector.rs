use dashmap::DashMap;
use serenity::model::id::{ChannelId, GuildId, UserId};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(3);
const DISTINCT_CHANNEL_THRESHOLD: usize = 3;

#[derive(Debug, Clone, Copy)]
struct Hit {
    channel: ChannelId,
    at: Instant,
}

#[derive(Debug, Default)]
struct UserState {
    hits: VecDeque<Hit>,
    firing: bool,
}

/// Snapshot of the sliding window that tripped the detector.
#[derive(Debug, Clone)]
pub struct SpamWindow {
    pub channels: Vec<ChannelId>,
    pub message_count: usize,
    pub span_ms: u128,
}

#[derive(Clone, Default)]
pub struct Detector {
    inner: Arc<DashMap<(GuildId, UserId), UserState>>,
}

impl Detector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a message. Returns `Some(window)` exactly once when the user
    /// crosses the cross-channel spam threshold; subsequent calls return
    /// `None` until [`release`] is called.
    pub fn record(
        &self,
        guild: GuildId,
        user: UserId,
        channel: ChannelId,
    ) -> Option<SpamWindow> {
        self.record_at(guild, user, channel, Instant::now())
    }

    fn record_at(
        &self,
        guild: GuildId,
        user: UserId,
        channel: ChannelId,
        now: Instant,
    ) -> Option<SpamWindow> {
        let mut state = self.inner.entry((guild, user)).or_default();

        if state.firing {
            return None;
        }

        while let Some(front) = state.hits.front() {
            if now.duration_since(front.at) > WINDOW {
                state.hits.pop_front();
            } else {
                break;
            }
        }

        state.hits.push_back(Hit { channel, at: now });

        let mut seen: Vec<ChannelId> = Vec::new();
        for hit in &state.hits {
            if !seen.contains(&hit.channel) {
                seen.push(hit.channel);
            }
        }

        if seen.len() < DISTINCT_CHANNEL_THRESHOLD {
            return None;
        }

        let earliest = state.hits.front().map(|h| h.at).unwrap_or(now);
        let latest = state.hits.back().map(|h| h.at).unwrap_or(now);
        let window = SpamWindow {
            channels: seen,
            message_count: state.hits.len(),
            span_ms: latest.duration_since(earliest).as_millis(),
        };

        state.hits.clear();
        state.firing = true;

        Some(window)
    }

    /// Call after enforcement completes so the user can re-trigger if they
    /// reappear (e.g. an unban + re-join).
    pub fn release(&self, guild: GuildId, user: UserId) {
        self.inner.remove(&(guild, user));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> (GuildId, UserId, [ChannelId; 4]) {
        (
            GuildId::new(1),
            UserId::new(42),
            [
                ChannelId::new(10),
                ChannelId::new(11),
                ChannelId::new(12),
                ChannelId::new(13),
            ],
        )
    }

    #[test]
    fn under_threshold_does_not_fire() {
        let d = Detector::new();
        let (g, u, c) = ids();
        let now = Instant::now();
        assert!(d.record_at(g, u, c[0], now).is_none());
        assert!(d.record_at(g, u, c[1], now).is_none());
    }

    #[test]
    fn three_distinct_channels_in_window_fires() {
        let d = Detector::new();
        let (g, u, c) = ids();
        let now = Instant::now();
        assert!(d.record_at(g, u, c[0], now).is_none());
        assert!(d.record_at(g, u, c[1], now).is_none());
        let window = d.record_at(g, u, c[2], now).expect("should fire");
        assert_eq!(window.channels.len(), 3);
        assert_eq!(window.message_count, 3);
        assert_eq!(window.span_ms, 0);
    }

    #[test]
    fn same_channel_repeated_does_not_fire() {
        let d = Detector::new();
        let (g, u, c) = ids();
        let now = Instant::now();
        for _ in 0..10 {
            assert!(d.record_at(g, u, c[0], now).is_none());
        }
    }

    #[test]
    fn outside_window_does_not_fire() {
        let d = Detector::new();
        let (g, u, c) = ids();
        let t0 = Instant::now();
        assert!(d.record_at(g, u, c[0], t0).is_none());
        assert!(d
            .record_at(g, u, c[1], t0 + Duration::from_millis(500))
            .is_none());
        assert!(d
            .record_at(g, u, c[2], t0 + Duration::from_secs(4))
            .is_none());
    }

    #[test]
    fn second_fire_blocked_until_release() {
        let d = Detector::new();
        let (g, u, c) = ids();
        let now = Instant::now();
        assert!(d.record_at(g, u, c[0], now).is_none());
        assert!(d.record_at(g, u, c[1], now).is_none());
        assert!(d.record_at(g, u, c[2], now).is_some());
        assert!(d.record_at(g, u, c[0], now).is_none());
        assert!(d.record_at(g, u, c[1], now).is_none());
        assert!(d.record_at(g, u, c[3], now).is_none());

        d.release(g, u);

        assert!(d.record_at(g, u, c[0], now).is_none());
        assert!(d.record_at(g, u, c[1], now).is_none());
        assert!(d.record_at(g, u, c[2], now).is_some());
    }

    #[test]
    fn window_records_span_and_message_count() {
        let d = Detector::new();
        let (g, u, c) = ids();
        let t0 = Instant::now();
        assert!(d.record_at(g, u, c[0], t0).is_none());
        assert!(d
            .record_at(g, u, c[1], t0 + Duration::from_millis(500))
            .is_none());
        let win = d
            .record_at(g, u, c[2], t0 + Duration::from_millis(1500))
            .expect("fires");
        assert_eq!(win.message_count, 3);
        assert_eq!(win.channels, vec![c[0], c[1], c[2]]);
        assert_eq!(win.span_ms, 1500);
    }

    #[test]
    fn many_channels_all_counted_no_cap_loss() {
        let d = Detector::new();
        let (g, u, _) = ids();
        let now = Instant::now();
        let mut fired = false;
        for i in 0..20u64 {
            let ch = ChannelId::new(1000 + i);
            if let Some(win) = d.record_at(g, u, ch, now) {
                assert_eq!(win.channels.len(), 3);
                fired = true;
                break;
            }
        }
        assert!(fired);
    }
}
