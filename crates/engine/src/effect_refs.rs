//! How the effect commands (`effects.setParam`, the keyframe commands, `effects.toggleAnimation`,
//! `effects.resetParam`) find the effect and the parameter an agent names.
//!
//! An effect is its index on the clip, or its id (`transform`). A parameter is its id
//! (`scale_height`). Agents that come from another editor's project files know the names shown in
//! Effect Controls instead (`Transform`, `Scale Height`), so a name that is not an id is also
//! matched, case-insensitively, against the ids and the shown names. When nothing matches, the
//! error lists what the clip has, so the next call can be right.

use filmcraft_project::{EffectInstance, TrackItem};
use serde_json::Value;

fn norm(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

/// The index of the effect `eff` (an index, an id or a shown name) on `it`, or a message naming the
/// effects the clip has.
pub(crate) fn effect_index(it: &TrackItem, eff: &Value) -> Result<usize, String> {
    let found = match eff {
        Value::Number(n) => n.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|i| *i < it.effects.len()),
        Value::String(name) => it.effects.iter().position(|e| &e.effect == name).or_else(|| {
            let want = norm(name);
            it.effects.iter().position(|e| norm(&e.effect) == want || e.def().is_some_and(|d| norm(d.name) == want))
        }),
        _ => None,
    };
    found.ok_or_else(|| {
        let have: Vec<String> = it
            .effects
            .iter()
            .enumerate()
            .map(|(i, e)| match e.def() {
                Some(d) => format!("{i} {} ({})", e.effect, d.name),
                None => format!("{i} {}", e.effect),
            })
            .collect();
        format!("no effect {eff} on clip {} (it has: {}); `effect` is an index or an id from that list, and effects.apply adds one", it.id.0, have.join(", "))
    })
}

/// The id of the parameter `pid` (an id or a shown name) of `e`, or a message naming its
/// parameters.
pub(crate) fn param_id(e: &EffectInstance, pid: &str) -> Result<String, String> {
    if e.params.contains_key(pid) || e.def().is_some_and(|d| d.param(pid).is_some()) {
        return Ok(pid.to_string());
    }
    let want = norm(pid);
    let def = e.def();
    if let Some(d) = def.and_then(|d| d.params.iter().find(|p| norm(p.id) == want || norm(p.label) == want)) {
        return Ok(d.id.to_string());
    }
    if let Some(k) = e.params.keys().find(|k| norm(k) == want) {
        return Ok(k.clone());
    }
    let have: Vec<String> = match def {
        Some(d) if !d.params.is_empty() => d.params.iter().map(|p| format!("{} ({})", p.id, p.label)).collect(),
        _ => e.params.keys().cloned().collect(),
    };
    Err(format!("no param `{pid}` on {} (params: {})", e.effect, have.join(", ")))
}
