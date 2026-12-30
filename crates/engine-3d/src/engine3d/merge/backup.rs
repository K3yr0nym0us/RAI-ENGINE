//! Automatic hidden copies made before merging entities.
//!
//! Every merge copies each source entity while still separate, places the copy
//! far underground and names it `backup_merge_<source id>_<UTC date>_<name>`.
//! The date is refreshed when the backup is copied, pasted or moved, and the
//! copy is removed once it has stayed unused for [`MERGE_BACKUP_TTL`].

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use glam::Vec3;

use crate::engine3d::ecs::{EntityId, NameComponent};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent, send_event};

/// Name prefix of every automatic merge backup.
pub const MERGE_BACKUP_PREFIX: &str = "backup_merge_";
/// How far below the source an automatic merge backup is placed.
pub const MERGE_BACKUP_DEPTH: f32 = 1000.0;
/// Time an unused merge backup is kept before being removed.
pub const MERGE_BACKUP_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Minimum interval between expired-backup scans.
pub const MERGE_BACKUP_SWEEP_INTERVAL: Duration = Duration::from_secs(60);

/// Parsed parts of an automatic merge backup name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeBackupName {
    pub source_id: EntityId,
    pub unix_secs: u64,
    pub original: String,
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// `YYYYMMDD-HHMMSS` in UTC for a Unix timestamp in seconds.
pub fn format_timestamp(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let seconds_of_day = unix_secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// Parses a `YYYYMMDD-HHMMSS` UTC stamp into Unix seconds.
pub fn parse_timestamp(stamp: &str) -> Option<u64> {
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

/// Full name of a merge backup.
pub fn format_merge_backup_name(source_id: EntityId, unix_secs: u64, original: &str) -> String {
    let original = original.trim();
    let original = if original.is_empty() {
        "Entity"
    } else {
        original
    };
    format!(
        "{MERGE_BACKUP_PREFIX}{source_id}_{}_{original}",
        format_timestamp(unix_secs)
    )
}

/// Parses a merge backup name; `None` for any other entity name.
pub fn parse_merge_backup_name(name: &str) -> Option<MergeBackupName> {
    let rest = name.strip_prefix(MERGE_BACKUP_PREFIX)?;
    let (id_part, rest) = rest.split_once('_')?;
    let source_id: EntityId = id_part.parse().ok()?;
    let stamp = rest.get(..15)?;
    let unix_secs = parse_timestamp(stamp)?;
    let original = rest.get(15..).and_then(|tail| tail.strip_prefix('_'))?;
    Some(MergeBackupName {
        source_id,
        unix_secs,
        original: if original.is_empty() {
            "Entity".to_string()
        } else {
            original.to_string()
        },
    })
}

pub fn is_merge_backup_name(name: &str) -> bool {
    parse_merge_backup_name(name).is_some()
}

fn backup_expired(created_unix: u64, now_unix: u64) -> bool {
    now_unix.saturating_sub(created_unix) >= MERGE_BACKUP_TTL.as_secs()
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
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
    /// Creates a hidden underground copy of every entity about to be merged.
    pub(crate) fn create_merge_backups(&mut self, ids: &[EntityId]) {
        let now = now_unix_secs();
        let mut pairs = Vec::new();
        for &source_id in ids {
            let Some(entry) = self.clipboard_entry(source_id) else {
                log::warn!("[Fusión] no se pudo respaldar la entidad {source_id}");
                continue;
            };
            let original = entry.name.clone();
            let mut stamp = now;
            let mut name = format_merge_backup_name(source_id, stamp, &original);
            for _ in 0..1024 {
                if !self.is_entity_name_taken(&name, None) {
                    break;
                }
                stamp = stamp.saturating_add(1);
                name = format_merge_backup_name(source_id, stamp, &original);
            }
            let position = (entry.transform.position - Vec3::Y * MERGE_BACKUP_DEPTH).to_array();
            let rotation = entry.transform.rotation.to_array();
            let scale = entry.transform.scale.to_array();
            let Some(backup_id) =
                self.spawn_clipboard_entry(&entry, name, position, rotation, scale, false)
            else {
                log::warn!("[Fusión] no se pudo crear la copia de la entidad {source_id}");
                continue;
            };
            pairs.push([source_id, backup_id]);
            log::info!(
                "[Fusión] copia de respaldo {} de la entidad {}",
                backup_id,
                source_id
            );
        }
        if !pairs.is_empty() {
            send_event(&EngineEvent::MergeBackupsCreated { pairs });
        }
    }

    /// Refreshes the usage date of a merge backup after it is copied, pasted
    /// or moved. Entities with any other name are ignored.
    pub(crate) fn touch_merge_backup(&mut self, id: EntityId) {
        let Some(current) = self.world.name(id).map(str::to_string) else {
            return;
        };
        let Some(backup) = parse_merge_backup_name(&current) else {
            return;
        };
        let mut stamp = now_unix_secs();
        let mut name = format_merge_backup_name(backup.source_id, stamp, &backup.original);
        for _ in 0..1024 {
            if !self.is_entity_name_taken(&name, Some(id)) {
                break;
            }
            stamp = stamp.saturating_add(1);
            name = format_merge_backup_name(backup.source_id, stamp, &backup.original);
        }
        if let Some(component) = self.world.get_mut::<NameComponent>(id) {
            component.name = name;
        }
    }

    /// Removes merge backups whose last use is older than [`MERGE_BACKUP_TTL`].
    pub(crate) fn prune_expired_merge_backups(&mut self) {
        self.prune_expired_merge_backups_at(now_unix_secs());
    }

    fn prune_expired_merge_backups_at(&mut self, now_unix: u64) {
        let expired: Vec<(EntityId, String)> = self
            .world
            .query::<NameComponent>()
            .filter_map(|(id, component)| {
                let backup = parse_merge_backup_name(&component.name)?;
                backup_expired(backup.unix_secs, now_unix).then(|| (id, component.name.clone()))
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
    fn timestamps_format_and_parse_utc() {
        assert_eq!(format_timestamp(0), "19700101-000000");
        assert_eq!(parse_timestamp("19700101-000000"), Some(0));
        assert_eq!(format_timestamp(1_700_000_000), "20231114-221320");
        assert_eq!(parse_timestamp("20231114-221320"), Some(1_700_000_000));
        assert_eq!(parse_timestamp("20231301-000000"), None);
        assert_eq!(parse_timestamp("20231114 221320"), None);
    }

    #[test]
    fn backup_names_round_trip_and_keep_original_name() {
        let name = format_merge_backup_name(42, 1_700_000_000, "Wooden_Door 02");
        assert!(is_merge_backup_name(&name));
        assert_eq!(
            parse_merge_backup_name(&name),
            Some(MergeBackupName {
                source_id: 42,
                unix_secs: 1_700_000_000,
                original: "Wooden_Door 02".to_string(),
            })
        );
        assert!(parse_merge_backup_name("Wooden_Door 02").is_none());
        assert!(parse_merge_backup_name("backup_merge_42_bad_Box").is_none());
        assert!(parse_merge_backup_name("backup_merge_x_20231114-221320_Box").is_none());
    }

    #[test]
    fn unused_backups_expire_after_the_ttl() {
        let ttl = MERGE_BACKUP_TTL.as_secs();
        assert!(!backup_expired(1_000, 1_000 + ttl - 1));
        assert!(backup_expired(1_000, 1_000 + ttl));
    }
}
