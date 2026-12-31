//! Multi-agent coordination for MCP writes sharing one editor session.
//!
//! Pure state and rules: no I/O and no clock. Callers pass a monotonic
//! millisecond timestamp (`now_ms`). The human user never goes through these
//! gates; the editor still calls [`Coordination::bump_entity`] (or
//! [`Coordination::bump_entities`]) after human edits so agents holding an old
//! `expected_versions` value are refused with [`CoordError::StaleVersion`].

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde_json::{Value, json};

pub(crate) const DEFAULT_LEASE_TTL_MS: u64 = 600_000;
const MAX_AGENT_ID_CHARS: usize = 64;

// ---- Agent identity ----

/// Caller identity on a tool call. `agent_id` is optional: callers without one
/// are anonymous and can still never acquire a lease.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct AgentId(String);

impl AgentId {
    /// Anonymous caller: matches no parsed id and cannot hold leases.
    pub(crate) fn anonymous() -> Self {
        Self(String::new())
    }

    pub(crate) fn parse(raw: &str) -> Result<Self, CoordError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CoordError::InvalidAgentId(
                "agent_id must be a non-empty string".into(),
            ));
        }
        let chars = trimmed.chars().count();
        if chars > MAX_AGENT_ID_CHARS {
            return Err(CoordError::InvalidAgentId(format!(
                "agent_id is too long ({chars} chars; max {MAX_AGENT_ID_CHARS})"
            )));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(CoordError::InvalidAgentId(
                "agent_id must not contain control characters".into(),
            ));
        }
        Ok(Self(trimmed.to_string()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

// ---- Errors ----

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CoordError {
    InvalidAgentId(String),
    InvalidArea(String),
    InvalidTtl(u64),
    UnknownResource(String),
    EntityLeaseConflict {
        scene_id: u64,
        entity_id: u64,
        holder: AgentId,
        remaining_ms: u64,
    },
    AreaLeaseConflict {
        scene_id: u64,
        holder: AgentId,
        requested: Area,
        existing: Area,
        remaining_ms: u64,
    },
    ResourceLeaseConflict {
        resource: GlobalResource,
        holder: AgentId,
        remaining_ms: u64,
    },
    StaleVersion {
        scene_id: u64,
        entity_id: u64,
        expected: u64,
        actual: u64,
    },
    EntityNotHeld {
        scene_id: u64,
        entity_id: u64,
        agent: AgentId,
    },
    ResourceNotHeld {
        resource: GlobalResource,
        agent: AgentId,
    },
    LeaseNotFound {
        lease_id: LeaseId,
    },
    LeaseNotHolder {
        lease_id: LeaseId,
        holder: AgentId,
    },
}

impl fmt::Display for CoordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAgentId(reason) => write!(f, "invalid agent_id: {reason}"),
            Self::InvalidArea(reason) => write!(f, "invalid area: {reason}"),
            Self::InvalidTtl(ttl) => write!(f, "invalid lease ttl: {ttl} ms (must be > 0)"),
            Self::UnknownResource(raw) => write!(
                f,
                "unknown resource '{raw}'; expected one of: {}",
                GlobalResource::ALL
                    .iter()
                    .map(|&resource| resource.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::EntityLeaseConflict {
                scene_id,
                entity_id,
                holder,
                remaining_ms,
            } => write!(
                f,
                "entity {entity_id} in scene {scene_id} is leased by agent '{holder}' for another {remaining_ms} ms; if you are '{holder}', send agent_id; wait for the lease to expire, ask the holder to release it, or choose another entity"
            ),
            Self::AreaLeaseConflict {
                scene_id,
                holder,
                requested,
                existing,
                remaining_ms,
            } => write!(
                f,
                "area x[{}..{}] z[{}..{}] in scene {scene_id} overlaps x[{}..{}] z[{}..{}] leased by agent '{holder}' for another {remaining_ms} ms; if you are '{holder}', send agent_id; move outside the leased area or wait for the lease to expire",
                requested.min_x(),
                requested.max_x(),
                requested.min_z(),
                requested.max_z(),
                existing.min_x(),
                existing.max_x(),
                existing.min_z(),
                existing.max_z()
            ),
            Self::ResourceLeaseConflict {
                resource,
                holder,
                remaining_ms,
            } => write!(
                f,
                "resource '{}' is exclusively leased by agent '{holder}' for another {remaining_ms} ms; if you are '{holder}', send agent_id; wait for the lease to expire or ask the holder to release it",
                resource.as_str()
            ),
            Self::StaleVersion {
                scene_id,
                entity_id,
                expected,
                actual,
            } => write!(
                f,
                "stale expected version for entity {entity_id} in scene {scene_id}: expected {expected}, current version is {actual}; read the entity again and retry"
            ),
            Self::EntityNotHeld {
                scene_id,
                entity_id,
                agent,
            } => write!(
                f,
                "agent '{agent}' does not hold a lease on entity {entity_id} in scene {scene_id}; acquire it first"
            ),
            Self::ResourceNotHeld { resource, agent } => write!(
                f,
                "agent '{agent}' does not hold the exclusive lease on '{}'; acquire it first",
                resource.as_str()
            ),
            Self::LeaseNotFound { lease_id } => write!(
                f,
                "lease {} does not exist or has expired; acquire a new lease",
                lease_id.as_u64()
            ),
            Self::LeaseNotHolder { lease_id, holder } => write!(
                f,
                "lease {} is held by agent '{holder}', not by the caller",
                lease_id.as_u64()
            ),
        }
    }
}

// ---- World-space area (x/z rectangle) ----

/// Axis-aligned rectangle in the world X/Z plane (Y is ignored). Rectangles are
/// closed and normalized; touching boundaries count as overlapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    min_x: f64,
    max_x: f64,
    min_z: f64,
    max_z: f64,
}

impl Area {
    fn validate(values: [f64; 4]) -> Result<(), CoordError> {
        if values.iter().any(|value| !value.is_finite()) {
            return Err(CoordError::InvalidArea(
                "x/z coordinates must be finite numbers".into(),
            ));
        }
        Ok(())
    }

    /// Rectangle from two opposite corners; corners may come in any order.
    pub(crate) fn from_bounds(x0: f64, z0: f64, x1: f64, z1: f64) -> Result<Self, CoordError> {
        Self::validate([x0, z0, x1, z1])?;
        Ok(Self {
            min_x: x0.min(x1),
            max_x: x0.max(x1),
            min_z: z0.min(z1),
            max_z: z0.max(z1),
        })
    }

    /// Rectangle from its center and non-negative half extents.
    pub(crate) fn from_center(
        center_x: f64,
        center_z: f64,
        half_x: f64,
        half_z: f64,
    ) -> Result<Self, CoordError> {
        Self::validate([center_x, center_z, half_x, half_z])?;
        if half_x < 0.0 || half_z < 0.0 {
            return Err(CoordError::InvalidArea(
                "half extents must not be negative".into(),
            ));
        }
        Self::from_bounds(
            center_x - half_x,
            center_z - half_z,
            center_x + half_x,
            center_z + half_z,
        )
    }

    /// Degenerate rectangle covering a single X/Z position.
    pub(crate) fn point(x: f64, z: f64) -> Result<Self, CoordError> {
        Self::from_bounds(x, z, x, z)
    }

    pub(crate) fn min_x(&self) -> f64 {
        self.min_x
    }

    pub(crate) fn max_x(&self) -> f64 {
        self.max_x
    }

    pub(crate) fn min_z(&self) -> f64 {
        self.min_z
    }

    pub(crate) fn max_z(&self) -> f64 {
        self.max_z
    }

    pub(crate) fn intersects(&self, other: &Self) -> bool {
        self.min_x <= other.max_x
            && other.min_x <= self.max_x
            && self.min_z <= other.max_z
            && other.min_z <= self.max_z
    }
}

// ---- Global exclusive resources ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum GlobalResource {
    PlayMode,
    ActiveScene,
    HudScreenEditing,
    AgentCamera,
}

impl GlobalResource {
    pub(crate) const ALL: [Self; 4] = [
        Self::PlayMode,
        Self::ActiveScene,
        Self::HudScreenEditing,
        Self::AgentCamera,
    ];

    pub(crate) fn parse(raw: &str) -> Result<Self, CoordError> {
        match raw.trim() {
            "play_mode" => Ok(Self::PlayMode),
            "active_scene" => Ok(Self::ActiveScene),
            "hud_screen_editing" => Ok(Self::HudScreenEditing),
            "agent_camera" => Ok(Self::AgentCamera),
            other => Err(CoordError::UnknownResource(other.to_string())),
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::PlayMode => "play_mode",
            Self::ActiveScene => "active_scene",
            Self::HudScreenEditing => "hud_screen_editing",
            Self::AgentCamera => "agent_camera",
        }
    }
}

impl fmt::Display for GlobalResource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

// ---- Leases ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct LeaseId(u64);

impl LeaseId {
    pub(crate) fn as_u64(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug)]
struct Lease {
    holder: AgentId,
    expires_at_ms: u64,
}

impl Lease {
    fn is_active(&self, now_ms: u64) -> bool {
        self.expires_at_ms > now_ms
    }

    fn remaining_ms(&self, now_ms: u64) -> u64 {
        self.expires_at_ms.saturating_sub(now_ms)
    }
}

#[derive(Clone, Debug)]
struct AreaLease {
    lease: Lease,
    scene_id: u64,
    area: Area,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct EntityKey {
    scene_id: u64,
    entity_id: u64,
}

// ---- Write intent ----

/// What a write touches: entity ids, optional world-space area, the scene it
/// applies to and the versions the caller observed before writing.
#[derive(Clone, Debug, Default)]
pub(crate) struct WriteIntent {
    pub scene_id: u64,
    pub entity_ids: Vec<u64>,
    pub area: Option<Area>,
    pub expected_versions: Vec<(u64, u64)>,
}

impl WriteIntent {
    pub(crate) fn new(scene_id: u64) -> Self {
        Self {
            scene_id,
            ..Self::default()
        }
    }

    pub(crate) fn with_entities(mut self, entity_ids: impl IntoIterator<Item = u64>) -> Self {
        self.entity_ids.extend(entity_ids);
        self
    }

    pub(crate) fn with_area(mut self, area: Area) -> Self {
        self.area = Some(area);
        self
    }

    pub(crate) fn expecting(mut self, entity_id: u64, version: u64) -> Self {
        self.expected_versions.push((entity_id, version));
        self
    }
}

// ---- Coordination state ----

#[derive(Clone, Debug)]
pub(crate) struct Coordination {
    default_ttl_ms: u64,
    entity_leases: HashMap<EntityKey, Lease>,
    area_leases: BTreeMap<LeaseId, AreaLease>,
    next_lease_id: u64,
    resource_leases: HashMap<GlobalResource, Lease>,
    versions: HashMap<EntityKey, u64>,
}

impl Default for Coordination {
    fn default() -> Self {
        Self {
            default_ttl_ms: DEFAULT_LEASE_TTL_MS,
            entity_leases: HashMap::new(),
            area_leases: BTreeMap::new(),
            next_lease_id: 1,
            resource_leases: HashMap::new(),
            versions: HashMap::new(),
        }
    }
}

impl Coordination {
    pub(crate) fn new() -> Self {
        Self::with_ttl(DEFAULT_LEASE_TTL_MS).unwrap_or_default()
    }

    pub(crate) fn with_ttl(default_ttl_ms: u64) -> Result<Self, CoordError> {
        if default_ttl_ms == 0 {
            return Err(CoordError::InvalidTtl(default_ttl_ms));
        }
        Ok(Self {
            default_ttl_ms,
            ..Self::default()
        })
    }

    pub(crate) fn default_ttl_ms(&self) -> u64 {
        self.default_ttl_ms
    }

    fn expiry_from(&self, now_ms: u64) -> u64 {
        now_ms.saturating_add(self.default_ttl_ms)
    }

    /// Drops every lease whose timeout has elapsed. Returns how many were
    /// removed. Checks always ignore expired leases even without pruning.
    pub(crate) fn prune_expired(&mut self, now_ms: u64) -> usize {
        let before = self
            .entity_leases
            .len()
            .saturating_add(self.area_leases.len())
            .saturating_add(self.resource_leases.len());
        self.entity_leases
            .retain(|_, lease| lease.is_active(now_ms));
        self.area_leases
            .retain(|_, area_lease| area_lease.lease.is_active(now_ms));
        self.resource_leases
            .retain(|_, lease| lease.is_active(now_ms));
        let after = self
            .entity_leases
            .len()
            .saturating_add(self.area_leases.len())
            .saturating_add(self.resource_leases.len());
        before.saturating_sub(after)
    }

    // ---- Entity leases ----

    /// Atomically leases `entity_ids` in `scene_id` to `agent`. Re-acquiring by
    /// the same holder refreshes the timeout; any active lease of another agent
    /// fails the whole call and reports its holder.
    pub(crate) fn acquire_entities(
        &mut self,
        agent: &AgentId,
        scene_id: u64,
        entity_ids: &[u64],
        now_ms: u64,
    ) -> Result<(), CoordError> {
        self.prune_expired(now_ms);
        let ids = unique_ids(entity_ids);
        for &entity_id in &ids {
            if let Some(lease) = self.entity_leases.get(&EntityKey {
                scene_id,
                entity_id,
            }) && lease.holder != *agent
            {
                return Err(CoordError::EntityLeaseConflict {
                    scene_id,
                    entity_id,
                    holder: lease.holder.clone(),
                    remaining_ms: lease.remaining_ms(now_ms),
                });
            }
        }
        let expires_at_ms = self.expiry_from(now_ms);
        for entity_id in ids {
            self.entity_leases.insert(
                EntityKey {
                    scene_id,
                    entity_id,
                },
                Lease {
                    holder: agent.clone(),
                    expires_at_ms,
                },
            );
        }
        Ok(())
    }

    /// Extends existing entity leases held by `agent`. Fails if the agent does
    /// not hold one of them; reports the holder if another agent does.
    pub(crate) fn renew_entities(
        &mut self,
        agent: &AgentId,
        scene_id: u64,
        entity_ids: &[u64],
        now_ms: u64,
    ) -> Result<(), CoordError> {
        self.prune_expired(now_ms);
        let ids = unique_ids(entity_ids);
        for &entity_id in &ids {
            match self.entity_leases.get(&EntityKey {
                scene_id,
                entity_id,
            }) {
                None => {
                    return Err(CoordError::EntityNotHeld {
                        scene_id,
                        entity_id,
                        agent: agent.clone(),
                    });
                }
                Some(lease) if lease.holder != *agent => {
                    return Err(CoordError::EntityLeaseConflict {
                        scene_id,
                        entity_id,
                        holder: lease.holder.clone(),
                        remaining_ms: lease.remaining_ms(now_ms),
                    });
                }
                Some(_) => {}
            }
        }
        let expires_at_ms = self.expiry_from(now_ms);
        for entity_id in ids {
            if let Some(lease) = self.entity_leases.get_mut(&EntityKey {
                scene_id,
                entity_id,
            }) {
                lease.expires_at_ms = expires_at_ms;
            }
        }
        Ok(())
    }

    /// Releases entity leases held by `agent`; returns how many were removed.
    /// Atomic: if another agent holds any requested id, nothing is released and
    /// the holder is reported.
    pub(crate) fn release_entities(
        &mut self,
        agent: &AgentId,
        scene_id: u64,
        entity_ids: &[u64],
        now_ms: u64,
    ) -> Result<usize, CoordError> {
        self.prune_expired(now_ms);
        let ids = unique_ids(entity_ids);
        for &entity_id in &ids {
            if let Some(lease) = self.entity_leases.get(&EntityKey {
                scene_id,
                entity_id,
            }) && lease.holder != *agent
            {
                return Err(CoordError::EntityLeaseConflict {
                    scene_id,
                    entity_id,
                    holder: lease.holder.clone(),
                    remaining_ms: lease.remaining_ms(now_ms),
                });
            }
        }
        let mut released = 0;
        for entity_id in ids {
            if self
                .entity_leases
                .remove(&EntityKey {
                    scene_id,
                    entity_id,
                })
                .is_some()
            {
                released += 1;
            }
        }
        Ok(released)
    }

    pub(crate) fn entity_lease_holder(
        &self,
        scene_id: u64,
        entity_id: u64,
        now_ms: u64,
    ) -> Option<&AgentId> {
        self.entity_leases
            .get(&EntityKey {
                scene_id,
                entity_id,
            })
            .filter(|lease| lease.is_active(now_ms))
            .map(|lease| &lease.holder)
    }

    // ---- Area leases ----

    /// Exclusively leases a world-space X/Z rectangle in `scene_id`. Overlap
    /// with another agent's active area lease fails and reports its holder.
    /// Overlap with the same agent's own leases is allowed. Returns the lease
    /// handle used by [`Self::renew_area`] and [`Self::release_area`].
    pub(crate) fn acquire_area(
        &mut self,
        agent: &AgentId,
        scene_id: u64,
        area: Area,
        now_ms: u64,
    ) -> Result<LeaseId, CoordError> {
        self.prune_expired(now_ms);
        for area_lease in self.area_leases.values() {
            if area_lease.scene_id != scene_id
                || area_lease.lease.holder == *agent
                || !area_lease.area.intersects(&area)
            {
                continue;
            }
            return Err(CoordError::AreaLeaseConflict {
                scene_id,
                holder: area_lease.lease.holder.clone(),
                requested: area,
                existing: area_lease.area,
                remaining_ms: area_lease.lease.remaining_ms(now_ms),
            });
        }
        let lease_id = LeaseId(self.next_lease_id);
        self.next_lease_id = self.next_lease_id.saturating_add(1);
        let expires_at_ms = self.expiry_from(now_ms);
        self.area_leases.insert(
            lease_id,
            AreaLease {
                lease: Lease {
                    holder: agent.clone(),
                    expires_at_ms,
                },
                scene_id,
                area,
            },
        );
        Ok(lease_id)
    }

    pub(crate) fn renew_area(
        &mut self,
        agent: &AgentId,
        lease_id: LeaseId,
        now_ms: u64,
    ) -> Result<(), CoordError> {
        self.prune_expired(now_ms);
        let expires_at_ms = self.expiry_from(now_ms);
        let Some(area_lease) = self.area_leases.get_mut(&lease_id) else {
            return Err(CoordError::LeaseNotFound { lease_id });
        };
        if area_lease.lease.holder != *agent {
            return Err(CoordError::LeaseNotHolder {
                lease_id,
                holder: area_lease.lease.holder.clone(),
            });
        }
        area_lease.lease.expires_at_ms = expires_at_ms;
        Ok(())
    }

    /// Releases an area lease held by `agent`. Returns `false` when the lease
    /// is unknown or already expired; fails with the holder for another agent.
    pub(crate) fn release_area(
        &mut self,
        agent: &AgentId,
        lease_id: LeaseId,
        now_ms: u64,
    ) -> Result<bool, CoordError> {
        self.prune_expired(now_ms);
        let Some(area_lease) = self.area_leases.get(&lease_id) else {
            return Ok(false);
        };
        if area_lease.lease.holder != *agent {
            return Err(CoordError::LeaseNotHolder {
                lease_id,
                holder: area_lease.lease.holder.clone(),
            });
        }
        self.area_leases.remove(&lease_id);
        Ok(true)
    }

    // ---- Global resource leases ----

    /// Exclusively leases a global resource (`play_mode`, `active_scene`,
    /// `hud_screen_editing`, `agent_camera`). Re-acquiring by the same holder
    /// refreshes the timeout.
    pub(crate) fn acquire_resource(
        &mut self,
        agent: &AgentId,
        resource: GlobalResource,
        now_ms: u64,
    ) -> Result<(), CoordError> {
        self.prune_expired(now_ms);
        if let Some(lease) = self.resource_leases.get(&resource)
            && lease.holder != *agent
        {
            return Err(CoordError::ResourceLeaseConflict {
                resource,
                holder: lease.holder.clone(),
                remaining_ms: lease.remaining_ms(now_ms),
            });
        }
        let expires_at_ms = self.expiry_from(now_ms);
        self.resource_leases.insert(
            resource,
            Lease {
                holder: agent.clone(),
                expires_at_ms,
            },
        );
        Ok(())
    }

    pub(crate) fn renew_resource(
        &mut self,
        agent: &AgentId,
        resource: GlobalResource,
        now_ms: u64,
    ) -> Result<(), CoordError> {
        self.prune_expired(now_ms);
        let expires_at_ms = self.expiry_from(now_ms);
        let Some(lease) = self.resource_leases.get_mut(&resource) else {
            return Err(CoordError::ResourceNotHeld {
                resource,
                agent: agent.clone(),
            });
        };
        if lease.holder != *agent {
            return Err(CoordError::ResourceLeaseConflict {
                resource,
                holder: lease.holder.clone(),
                remaining_ms: lease.remaining_ms(now_ms),
            });
        }
        lease.expires_at_ms = expires_at_ms;
        Ok(())
    }

    /// Renews every active entity, area and resource lease held by `agent`.
    pub(crate) fn renew_holder_leases(&mut self, agent: &AgentId, now_ms: u64) -> usize {
        self.prune_expired(now_ms);
        let expires_at_ms = self.expiry_from(now_ms);
        let leases = self
            .entity_leases
            .values_mut()
            .chain(self.area_leases.values_mut().map(|area| &mut area.lease))
            .chain(self.resource_leases.values_mut());
        let mut renewed = 0;
        for lease in leases.filter(|lease| lease.holder == *agent) {
            lease.expires_at_ms = expires_at_ms;
            renewed += 1;
        }
        renewed
    }

    /// Releases a global resource lease held by `agent`. Returns `false` when
    /// the resource is free; fails with the holder when another agent owns it.
    pub(crate) fn release_resource(
        &mut self,
        agent: &AgentId,
        resource: GlobalResource,
        now_ms: u64,
    ) -> Result<bool, CoordError> {
        self.prune_expired(now_ms);
        let Some(lease) = self.resource_leases.get(&resource) else {
            return Ok(false);
        };
        if lease.holder != *agent {
            return Err(CoordError::ResourceLeaseConflict {
                resource,
                holder: lease.holder.clone(),
                remaining_ms: lease.remaining_ms(now_ms),
            });
        }
        self.resource_leases.remove(&resource);
        Ok(true)
    }

    /// Checks whether `agent` may act on an exclusively leased resource without
    /// changing lease state.
    pub(crate) fn check_resource(
        &self,
        agent: &AgentId,
        resource: GlobalResource,
        now_ms: u64,
    ) -> Result<(), CoordError> {
        if let Some(holder) = self.resource_holder(resource, now_ms)
            && holder != agent
            && let Some(lease) = self.resource_leases.get(&resource)
        {
            return Err(CoordError::ResourceLeaseConflict {
                resource,
                holder: holder.clone(),
                remaining_ms: lease.remaining_ms(now_ms),
            });
        }
        Ok(())
    }

    pub(crate) fn resource_holder(
        &self,
        resource: GlobalResource,
        now_ms: u64,
    ) -> Option<&AgentId> {
        self.resource_leases
            .get(&resource)
            .filter(|lease| lease.is_active(now_ms))
            .map(|lease| &lease.holder)
    }

    // ---- Per-entity versions (optimistic concurrency) ----

    /// Current version of an entity, `0` before its first recorded change.
    pub(crate) fn version(&self, scene_id: u64, entity_id: u64) -> u64 {
        self.versions
            .get(&EntityKey {
                scene_id,
                entity_id,
            })
            .copied()
            .unwrap_or(0)
    }

    /// Records a change of one entity and returns its new version. Human edits
    /// call this unconditionally: the human user is never gated.
    pub(crate) fn bump_entity(&mut self, scene_id: u64, entity_id: u64) -> u64 {
        let version = self
            .versions
            .entry(EntityKey {
                scene_id,
                entity_id,
            })
            .or_insert(0);
        *version = version.saturating_add(1);
        *version
    }

    /// Records a change of several entities (deduplicated, first-seen order)
    /// and returns `(entity_id, new_version)` pairs for the response.
    pub(crate) fn bump_entities(&mut self, scene_id: u64, entity_ids: &[u64]) -> Vec<(u64, u64)> {
        unique_ids(entity_ids)
            .into_iter()
            .map(|entity_id| (entity_id, self.bump_entity(scene_id, entity_id)))
            .collect()
    }

    /// Records an entity deletion: bumps its version so stale writes fail and
    /// drops its entity lease so a recycled id is not left blocked.
    pub(crate) fn remove_entity(&mut self, scene_id: u64, entity_id: u64) -> u64 {
        let version = self.bump_entity(scene_id, entity_id);
        self.entity_leases.remove(&EntityKey {
            scene_id,
            entity_id,
        });
        version
    }

    // ---- Write gate ----

    /// Answers whether `agent` may run the write described by `intent` at
    /// `now_ms`. Read-only: it never mutates leases or versions. Refuses when:
    /// 1. a requested entity id is leased by another agent (reports holder),
    /// 2. the requested area overlaps an area leased by another agent (reports
    ///    holder), or
    /// 3. an expected version is stale (reports expected vs current).
    ///
    /// The agent's own leases never block it, and nothing here is consulted for
    /// human edits.
    pub(crate) fn check_write(
        &self,
        agent: &AgentId,
        intent: &WriteIntent,
        now_ms: u64,
    ) -> Result<(), CoordError> {
        for &entity_id in &intent.entity_ids {
            if let Some(holder) = self.entity_lease_holder(intent.scene_id, entity_id, now_ms)
                && holder != agent
                && let Some(lease) = self.entity_leases.get(&EntityKey {
                    scene_id: intent.scene_id,
                    entity_id,
                })
            {
                return Err(CoordError::EntityLeaseConflict {
                    scene_id: intent.scene_id,
                    entity_id,
                    holder: holder.clone(),
                    remaining_ms: lease.remaining_ms(now_ms),
                });
            }
        }
        if let Some(area) = intent.area {
            for area_lease in self.area_leases.values() {
                if area_lease.scene_id != intent.scene_id
                    || !area_lease.lease.is_active(now_ms)
                    || area_lease.lease.holder == *agent
                    || !area_lease.area.intersects(&area)
                {
                    continue;
                }
                return Err(CoordError::AreaLeaseConflict {
                    scene_id: intent.scene_id,
                    holder: area_lease.lease.holder.clone(),
                    requested: area,
                    existing: area_lease.area,
                    remaining_ms: area_lease.lease.remaining_ms(now_ms),
                });
            }
        }
        for &(entity_id, expected) in &intent.expected_versions {
            let actual = self.version(intent.scene_id, entity_id);
            if actual != expected {
                return Err(CoordError::StaleVersion {
                    scene_id: intent.scene_id,
                    entity_id,
                    expected,
                    actual,
                });
            }
        }
        Ok(())
    }

    /// [`Self::check_write`] with optional agent; `None` is anonymous.
    pub(crate) fn check_write_as(
        &self,
        agent: Option<&AgentId>,
        intent: &WriteIntent,
        now_ms: u64,
    ) -> Result<(), CoordError> {
        match agent {
            Some(agent) => self.check_write(agent, intent, now_ms),
            None => self.check_write(&AgentId::anonymous(), intent, now_ms),
        }
    }

    /// [`Self::check_resource`] with optional agent; `None` is anonymous.
    pub(crate) fn check_resource_as(
        &self,
        agent: Option<&AgentId>,
        resource: GlobalResource,
        now_ms: u64,
    ) -> Result<(), CoordError> {
        match agent {
            Some(agent) => self.check_resource(agent, resource, now_ms),
            None => self.check_resource(&AgentId::anonymous(), resource, now_ms),
        }
    }

    /// Gates one effect (entity ids, area, resources) and optional expected
    /// versions before an MCP write. Errors are user-facing strings.
    pub(crate) fn check_effect(
        &self,
        agent: Option<&AgentId>,
        scene_id: u64,
        effect: &CommandEffect,
        expected_versions: &[(u64, u64)],
        alive_ids: &[u64],
        now_ms: u64,
    ) -> Result<(), String> {
        let mut entity_ids = effect.entity_ids.clone();
        if effect.scene_wide {
            entity_ids.extend_from_slice(alive_ids);
        }
        let mut intent = WriteIntent::new(scene_id).with_entities(entity_ids);
        if let Some(area) = effect.area {
            intent = intent.with_area(area);
        }
        for &(entity_id, version) in expected_versions {
            intent = intent.expecting(entity_id, version);
        }
        self.check_write_as(agent, &intent, now_ms)
            .map_err(|error| error.to_string())?;
        for &resource in &effect.resources {
            self.check_resource_as(agent, resource, now_ms)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// Gates an `engine_command` batch before any command is dispatched.
    pub(crate) fn check_commands(
        &self,
        agent: Option<&AgentId>,
        scene_id: u64,
        commands: &[Value],
        expected_versions: &[(u64, u64)],
        alive_ids: &[u64],
        now_ms: u64,
    ) -> Result<(), String> {
        if commands.is_empty() {
            return self.check_effect(
                agent,
                scene_id,
                &CommandEffect::default(),
                expected_versions,
                alive_ids,
                now_ms,
            );
        }
        let no_versions: &[(u64, u64)] = &[];
        for (index, command) in commands.iter().enumerate() {
            let effect = command_effect(command);
            let versions = if index == 0 {
                expected_versions
            } else {
                no_versions
            };
            self.check_effect(agent, scene_id, &effect, versions, alive_ids, now_ms)?;
        }
        Ok(())
    }

    /// Records the entity changes of a dispatched command and bumps versions.
    /// Called for human and agent commands alike; the human is never gated.
    pub(crate) fn record_command(
        &mut self,
        scene_id: u64,
        command: &Value,
        alive_before: &[u64],
        now_ms: u64,
    ) -> Vec<(u64, u64)> {
        self.prune_expired(now_ms);
        let CommandEffect {
            mut entity_ids,
            scene_wide,
            ..
        } = command_effect(command);
        if scene_wide {
            entity_ids.extend_from_slice(alive_before);
        }
        self.bump_entities(scene_id, &entity_ids)
    }

    /// Adds the current `version` to every entity of an `entity_list` event.
    pub(crate) fn decorate_entity_list(&self, event: &mut Value, scene_id: u64) {
        let Some(entities) = event.get_mut("entities").and_then(Value::as_array_mut) else {
            return;
        };
        for entity in entities {
            let Some(object) = entity.as_object_mut() else {
                continue;
            };
            let Some(entity_id) = object.get("id").and_then(Value::as_u64) else {
                continue;
            };
            object.insert(
                "version".into(),
                Value::from(self.version(scene_id, entity_id)),
            );
        }
    }
}

fn unique_ids(entity_ids: &[u64]) -> Vec<u64> {
    let mut unique = Vec::with_capacity(entity_ids.len());
    for &entity_id in entity_ids {
        if !unique.contains(&entity_id) {
            unique.push(entity_id);
        }
    }
    unique
}

// ---- Tool arguments and command effects ----

/// Optional `agent_id` argument on mutating tools.
pub(crate) fn parse_agent_id_arg(args: &Value) -> Result<Option<AgentId>, String> {
    match args.get("agent_id") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => AgentId::parse(raw)
            .map(Some)
            .map_err(|error| error.to_string()),
        Some(_) => Err("agent_id must be a string".into()),
    }
}

/// Optional `scene_id` argument: absent means the active scene; a value that
/// differs from the active scene is rejected.
pub(crate) fn parse_scene_id_arg(args: &Value, active_scene_id: u64) -> Result<u64, String> {
    match args.get("scene_id") {
        None | Some(Value::Null) => Ok(active_scene_id),
        Some(value) => {
            let Some(scene_id) = value.as_u64() else {
                return Err("scene_id must be a non-negative integer".into());
            };
            if scene_id != active_scene_id {
                return Err(format!(
                    "scene_id {scene_id} is not the active scene (active scene_id is {active_scene_id})"
                ));
            }
            Ok(scene_id)
        }
    }
}

/// Optional `expected_versions` argument: object mapping entity id to version.
pub(crate) fn parse_expected_versions_arg(args: &Value) -> Result<Vec<(u64, u64)>, String> {
    let Some(value) = args
        .get("expected_versions")
        .filter(|value| !value.is_null())
    else {
        return Ok(Vec::new());
    };
    let Some(object) = value.as_object() else {
        return Err("expected_versions must be an object mapping entity id to version".into());
    };
    let mut expected = Vec::with_capacity(object.len());
    for (key, value) in object {
        let entity_id = key.parse::<u64>().map_err(|_| {
            format!("expected_versions key '{key}' must be a non-negative integer entity id")
        })?;
        let version = value.as_u64().ok_or_else(|| {
            format!("expected_versions['{key}'] must be a non-negative integer version")
        })?;
        expected.push((entity_id, version));
    }
    Ok(expected)
}

/// Entity ids, world area, global resources and whole-scene flag touched by a
/// write. Used to gate MCP writes and to bump versions after dispatch.
#[derive(Clone, Debug, Default)]
pub(crate) struct CommandEffect {
    pub entity_ids: Vec<u64>,
    pub area: Option<Area>,
    pub resources: Vec<GlobalResource>,
    pub scene_wide: bool,
}

impl CommandEffect {
    /// Entity ids to bump/read after the write, including all live ids for a
    /// scene-wide effect.
    pub(crate) fn touched_ids(&self, alive_ids: &[u64]) -> Vec<u64> {
        let mut ids = self.entity_ids.clone();
        if self.scene_wide {
            ids.extend_from_slice(alive_ids);
        }
        unique_ids(&ids)
    }
}

fn push_id(ids: &mut Vec<u64>, value: Option<&Value>) {
    if let Some(id) = value.and_then(Value::as_u64)
        && !ids.contains(&id)
    {
        ids.push(id);
    }
}

fn push_id_array(ids: &mut Vec<u64>, value: Option<&Value>) {
    if let Some(items) = value.and_then(Value::as_array) {
        for item in items {
            push_id(ids, Some(item));
        }
    }
}

fn position_area(value: &Value) -> Option<Area> {
    let array = value.as_array()?;
    if array.len() < 3 {
        return None;
    }
    let x = array.first()?.as_f64()?;
    let z = array.get(2)?.as_f64()?;
    Area::point(x, z).ok()
}

fn command_area(cmd: &str, command: &Value) -> Option<Area> {
    if cmd == "terraform_ground" {
        let center_x = command.get("center_x")?.as_f64()?;
        let center_z = command.get("center_z")?.as_f64()?;
        let half = command.get("size")?.as_f64()?.max(0.0) / 2.0;
        return Area::from_center(center_x, center_z, half, half).ok();
    }
    if cmd == "add_particle_emitter" || cmd == "set_particle_emitter" {
        let position = command.get("position")?.as_array()?;
        let center_x = position.first()?.as_f64()?;
        let center_z = position.get(2)?.as_f64()?;
        let half = command
            .get("radius")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .max(0.0);
        return Area::from_center(center_x, center_z, half, half).ok();
    }
    if let Some(position) = command.get("position")
        && let Some(area) = position_area(position)
    {
        return Some(area);
    }
    if matches!(
        cmd,
        "spawn_editor_box" | "spawn_cached_model" | "spawn_plane_area" | "spawn_blueprint_instance"
    ) {
        return Area::point(0.0, 0.0).ok();
    }
    None
}

fn command_uses_id_field(cmd: &str) -> bool {
    matches!(
        cmd,
        "replace_entity_model"
            | "set_transform"
            | "set_entity_name"
            | "remove_entity"
            | "set_physics"
            | "set_animation"
            | "remove_animation"
            | "set_default_animation"
            | "play_animation"
            | "stop_animation"
            | "load_script"
            | "run_control_script"
            | "set_control_bindings"
            | "unload_script"
            | "set_entity_hardness"
            | "set_ground_blend"
            | "set_entity_npc"
            | "set_npc_ai"
            | "set_interactable"
            | "set_entity_colision"
            | "set_footstep_entity"
            | "set_box_shape"
            | "set_animation_root_motion"
            | "set_projectile_config"
            | "apply_entity_restore"
            | "sculpt_object"
            | "reset_sculpt"
    )
}

fn command_uses_entity_id_field(cmd: &str) -> bool {
    matches!(
        cmd,
        "upsert_entity_socket"
            | "remove_entity_socket"
            | "set_bone_physics"
            | "remove_bone_physics"
    )
}

/// Effect of one engine command on entity versions, area leases and resources.
pub(crate) fn command_effect(command: &Value) -> CommandEffect {
    let Some(cmd) = command.get("cmd").and_then(Value::as_str) else {
        return CommandEffect::default();
    };
    let mut effect = CommandEffect::default();
    match cmd {
        "set_preview_playing" => effect.resources.push(GlobalResource::PlayMode),
        "switch_editor_scene" | "create_editor_scene" | "delete_editor_scene" => {
            effect.resources.push(GlobalResource::ActiveScene);
        }
        "set_player_ui_edit_mode" => effect.resources.push(GlobalResource::HudScreenEditing),
        "undo"
        | "redo"
        | "clear_scene_content"
        | "reset_played_scene"
        | "world_gen_start"
        | "world_gen_reset"
        | "world_gen_scatter"
        | "sync_interaction_tooltips"
        | "eval_rhai_snippet" => {
            effect.scene_wide = true;
        }
        _ => {}
    }
    if matches!(cmd, "merge_entities" | "fuse_entities" | "delete_entities") {
        push_id_array(&mut effect.entity_ids, command.get("ids"));
    }
    if command_uses_id_field(cmd) {
        push_id(&mut effect.entity_ids, command.get("id"));
    }
    if command_uses_entity_id_field(cmd) {
        push_id(&mut effect.entity_ids, command.get("entity_id"));
    }
    if matches!(cmd, "set_retarget_source" | "remove_retarget_source") {
        push_id(&mut effect.entity_ids, command.get("target_id"));
    }
    if cmd == "attach_to_socket" {
        push_id(&mut effect.entity_ids, command.get("host_id"));
        push_id_array(&mut effect.entity_ids, command.get("child_ids"));
    }
    if cmd == "detach_from_socket" {
        push_id(&mut effect.entity_ids, command.get("child_id"));
    }
    effect.area = command_area(cmd, command);
    effect
}

/// Effect of one `editor_action` on entity versions, area leases and resources.
pub(crate) fn editor_action_effect(action: &str, args: &Value) -> CommandEffect {
    let mut effect = CommandEffect::default();
    match action {
        "create_screen" | "update_screen" | "delete_screen" | "duplicate_screen"
        | "set_screen_scope" | "edit_screen" | "end_edit_screen" => {
            effect.resources.push(GlobalResource::HudScreenEditing);
        }
        "simulate_input" => effect.resources.push(GlobalResource::PlayMode),
        "place_blueprint" => {
            effect.area = match args.get("position") {
                Some(value) if !value.is_null() => position_area(value),
                _ => Area::point(0.0, 0.0).ok(),
            };
        }
        "create_blueprint" => {
            push_id(&mut effect.entity_ids, args.get("entity_id"));
            push_id_array(&mut effect.entity_ids, args.get("entity_ids"));
        }
        "update_blueprint" | "delete_blueprint" => effect.scene_wide = true,
        "create_tooltip" | "update_tooltip" | "delete_tooltip" => {
            push_id(&mut effect.entity_ids, args.get("entity_id"));
        }
        _ => {}
    }
    effect
}

fn parse_lease_id(value: Option<&Value>) -> Result<LeaseId, String> {
    value
        .and_then(Value::as_u64)
        .map(LeaseId)
        .ok_or_else(|| "lease_id (non-negative integer) is required".to_string())
}

fn parse_area_arg(value: &Value) -> Result<Area, String> {
    let array = value
        .as_array()
        .ok_or_else(|| "area must be [x0, z0, x1, z1]".to_string())?;
    if array.len() != 4 {
        return Err("area must be [x0, z0, x1, z1]".into());
    }
    let mut values = [0.0_f64; 4];
    for (slot, item) in values.iter_mut().zip(array) {
        *slot = item
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or_else(|| "area must contain 4 finite numbers".to_string())?;
    }
    Area::from_bounds(values[0], values[1], values[2], values[3]).map_err(|error| error.to_string())
}

/// `editor_action` with `action: "lease"`: acquire, renew or release entity,
/// area or global-resource leases. Expired leases are released lazily.
pub(crate) fn apply_lease_action(
    coordination: &mut Coordination,
    args: &Value,
    active_scene_id: u64,
    now_ms: u64,
) -> Result<Value, String> {
    let Some(agent) = parse_agent_id_arg(args)? else {
        return Err("lease requires agent_id (non-empty string)".into());
    };
    let scene_id = parse_scene_id_arg(args, active_scene_id)?;
    let op = args.get("op").and_then(Value::as_str).unwrap_or("acquire");
    if !matches!(op, "acquire" | "renew" | "release") {
        return Err("lease op must be acquire, renew or release".into());
    }
    coordination.prune_expired(now_ms);
    let entities = args.get("entities").filter(|value| !value.is_null());
    let area = args.get("area").filter(|value| !value.is_null());
    let resource = args.get("resource").filter(|value| !value.is_null());
    let lease_id = args.get("lease_id").filter(|value| !value.is_null());

    if entities.is_some() {
        if area.is_some() || resource.is_some() || lease_id.is_some() {
            return Err("lease takes only one of entities, area/lease_id or resource".into());
        }
        let items = entities
            .and_then(Value::as_array)
            .ok_or_else(|| "entities must be an array of entity ids".to_string())?;
        let mut ids = Vec::with_capacity(items.len());
        for item in items {
            let id = item
                .as_u64()
                .ok_or_else(|| "entities must contain non-negative integer ids".to_string())?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return Err("entities must not be empty".into());
        }
        match op {
            "acquire" => coordination
                .acquire_entities(&agent, scene_id, &ids, now_ms)
                .map_err(|error| error.to_string())?,
            "renew" => coordination
                .renew_entities(&agent, scene_id, &ids, now_ms)
                .map_err(|error| error.to_string())?,
            _ => {
                let released = coordination
                    .release_entities(&agent, scene_id, &ids, now_ms)
                    .map_err(|error| error.to_string())?;
                return Ok(json!({ "ok": true, "op": op, "released": released }));
            }
        }
        return Ok(json!({
            "ok": true,
            "op": op,
            "scene_id": scene_id,
            "ttl_ms": coordination.default_ttl_ms(),
            "entity_ids": ids,
        }));
    }
    if area.is_some() || lease_id.is_some() {
        if resource.is_some() {
            return Err("lease takes only one of entities, area/lease_id or resource".into());
        }
        if op == "acquire" {
            let area = area.ok_or_else(|| {
                "lease acquire of an area requires area [x0, z0, x1, z1]".to_string()
            })?;
            let area = parse_area_arg(area)?;
            let lease = coordination
                .acquire_area(&agent, scene_id, area, now_ms)
                .map_err(|error| error.to_string())?;
            return Ok(json!({
                "ok": true,
                "op": op,
                "scene_id": scene_id,
                "ttl_ms": coordination.default_ttl_ms(),
                "lease_id": lease.as_u64(),
            }));
        }
        let lease = parse_lease_id(lease_id)?;
        if op == "renew" {
            coordination
                .renew_area(&agent, lease, now_ms)
                .map_err(|error| error.to_string())?;
            return Ok(json!({ "ok": true, "op": op, "lease_id": lease.as_u64() }));
        }
        let released = coordination
            .release_area(&agent, lease, now_ms)
            .map_err(|error| error.to_string())?;
        return Ok(json!({ "ok": true, "op": op, "released": released }));
    }
    let Some(resource) = resource else {
        return Err("lease requires entities, area/lease_id or resource".into());
    };
    let raw = resource
        .as_str()
        .ok_or_else(|| "resource must be a string".to_string())?;
    let resource = GlobalResource::parse(raw).map_err(|error| error.to_string())?;
    match op {
        "acquire" => coordination
            .acquire_resource(&agent, resource, now_ms)
            .map_err(|error| error.to_string())?,
        "renew" => coordination
            .renew_resource(&agent, resource, now_ms)
            .map_err(|error| error.to_string())?,
        _ => {
            let released = coordination
                .release_resource(&agent, resource, now_ms)
                .map_err(|error| error.to_string())?;
            return Ok(json!({
                "ok": true,
                "op": op,
                "resource": resource.as_str(),
                "released": released,
            }));
        }
    }
    Ok(json!({
        "ok": true,
        "op": op,
        "ttl_ms": coordination.default_ttl_ms(),
        "resource": resource.as_str(),
    }))
}

#[cfg(test)]
#[path = "coordination_tests.rs"]
mod tests;
