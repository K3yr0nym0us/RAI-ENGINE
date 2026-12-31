//! Expiry cleanup for legacy automatic merge backups.
//!
//! Merging no longer creates backups. Only the removal of existing
//! `backup_merge_<source id>_<UTC date>_<name>` entities after
//! [`MERGE_BACKUP_TTL`] is kept so old projects converge; remove this module
//! and its sweep in `engine/tick.rs` once no project can hold a legacy backup.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::engine3d::ecs::{EntityId, NameComponent};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineCommand, EngineCommandCommon};

const MERGE_BACKUP_PREFIX: &str = "backup_merge_";
/// Time a legacy merge backup is kept before being removed. Zero: the feature
/// was dropped, so every remaining backup is removed on the next sweep.
pub const MERGE_BACKUP_TTL: Duration = Duration::ZERO;
/// Minimum interval between expired-backup scans.
pub const MERGE_BACKUP_SWEEP_INTERVAL: Duration = Duration::from_secs(60);

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Parses a `YYYYMMDD-HHMMSS` UTC stamp into Unix seconds.
fn parse_timestamp(stamp: &str) -> Option<u64> {
    if stamp.len() != 15 || !stamp.is_ascii() || stamp.as_bytes()[8] != b'-' {
        return None;
    }
    let year: i64 = stamp.get(0..4)?.parse().ok()?;
    let month: u32 = stamp.get(4..6)?.parse().ok()?;
    let day: u32 = stamp.get(6..8)?.parse().ok()?;
    let hour: u64 = stamp.get(9..11)?.parse().ok()?;
    let minute: u64 = stamp.get(11..13)?.parse().ok()?;
    let second: u64 = stamp.get(13..15)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    Some(days as u64 * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Unix creation time encoded in a legacy merge backup name; `None` for any
/// other entity name.
fn parse_merge_backup_timestamp(name: &str) -> Option<u64> {
    let rest = name.strip_prefix(MERGE_BACKUP_PREFIX)?;
    let (id_part, rest) = rest.split_once('_')?;
    let _: EntityId = id_part.parse().ok()?;
    let stamp = rest.get(..15)?;
    let unix_secs = parse_timestamp(stamp)?;
    rest.get(15..)?.strip_prefix('_')?;
    Some(unix_secs)
}

fn backup_expired(created_unix: u64, now_unix: u64) -> bool {
    now_unix.saturating_sub(created_unix) >= MERGE_BACKUP_TTL.as_secs()
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = (if year >= 0 { year } else { year - 399 }) / 400;
    let yoe = (year - era * 400) as u64;
    let mp = (if month > 2 { month - 3 } else { month + 9 }) as u64;
    let doy = (153 * mp + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

impl State {
    /// Removes legacy merge backups older than [`MERGE_BACKUP_TTL`].
    pub(crate) fn prune_expired_merge_backups(&mut self) {
        self.prune_expired_merge_backups_at(now_unix_secs());
    }

    fn prune_expired_merge_backups_at(&mut self, now_unix: u64) {
        let expired: Vec<(EntityId, String)> = self
            .world
            .query::<NameComponent>()
            .filter_map(|(id, component)| {
                let created_unix = parse_merge_backup_timestamp(&component.name)?;
                backup_expired(created_unix, now_unix).then(|| (id, component.name.clone()))
            })
            .collect();
        for (id, name) in expired {
            log::info!("[Fusión] copia de respaldo caducada eliminada: {name}");
            self.handle_command(EngineCommand::Common(EngineCommandCommon::RemoveEntity {
                id,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_parse_utc() {
        assert_eq!(parse_timestamp("19700101-000000"), Some(0));
        assert_eq!(parse_timestamp("20231114-221320"), Some(1_700_000_000));
        assert_eq!(parse_timestamp("20231301-000000"), None);
        assert_eq!(parse_timestamp("20231114 221320"), None);
    }

    #[test]
    fn backup_names_yield_their_timestamp() {
        assert_eq!(
            parse_merge_backup_timestamp("backup_merge_42_20231114-221320_Wooden_Door 02"),
            Some(1_700_000_000)
        );
        assert_eq!(parse_merge_backup_timestamp("Wooden_Door 02"), None);
        assert_eq!(
            parse_merge_backup_timestamp("backup_merge_42_bad_Box"),
            None
        );
        assert_eq!(
            parse_merge_backup_timestamp("backup_merge_x_20231114-221320_Box"),
            None
        );
    }

    #[test]
    fn every_legacy_backup_is_expired() {
        assert!(backup_expired(1_000, 1_000));
        assert!(backup_expired(1_000, 999));
    }
}
