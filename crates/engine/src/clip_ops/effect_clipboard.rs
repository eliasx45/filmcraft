//! Effect Controls editing (fork feature, rescued from Elias's uncommitted work of Oct 2026):
//! Copy / Paste Effect, Copy / Paste / Delete Keyframes, Move Effect (drag to reorder) and
//! Remove Effects (several at once). Each edit is one undo step.

use super::common::retime_effect;
use super::{ClipId, EngineError, Result, Session, Tick, Value, bad, bool_p, clips_p, has_selection, json, u64_p, with_links};

pub(super) fn can_paste_effects(s: &Session) -> std::result::Result<(), String> {
    has_selection(s)?;
    if s.state.effect_clipboard.is_some() { Ok(()) } else { Err("copy an effect in Effect Controls first".into()) }
}

/// Copy Effect (Cmd+C in Effect Controls): the selected effect (or `indices` of `clip`, which
/// need no selection) with the clip it came from, for `effects.paste`.
pub(super) fn copy_effects(s: &mut Session, p: &Value) -> Result<Value> {
    let sel = s.state.selected_effect.clone();
    let clip = crate::commands::clip_p(p, "clip").or(sel.as_ref().map(|e| e.clip)).ok_or_else(|| bad("effects.copy", "select an effect in Effect Controls"))?;
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (tid, it) = seq.find_item(clip).ok_or_else(|| bad("effects.copy", "no such clip"))?;
    let kind = seq.track(tid).map(|t| t.kind).unwrap_or_default();
    let mut indices: Vec<usize> = match p.get("indices").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(|v| v.as_u64().and_then(|i| usize::try_from(i).ok())).filter(|i| *i < it.effects.len()).collect(),
        // the selection only names an effect of its own clip
        None => sel.filter(|e| e.clip == clip).and_then(|e| e.index(&it.effects)).into_iter().collect(),
    };
    // pasted in the order they are listed, each once
    indices.sort_unstable();
    indices.dedup();
    if indices.is_empty() {
        return Err(bad("effects.copy", "no effect selected"));
    }
    let names: Vec<String> = indices.iter().filter_map(|i| it.effects.get(*i).map(|e| e.effect.clone())).collect();
    s.state.effect_clipboard = Some((kind, it.clone(), indices));
    Ok(json!({"effects": names}))
}

/// Paste Effect (Cmd+V after Copy Effect): fixed effects (Motion, Opacity, Volume…) replace the
/// target's, other effects are added on top, keyframes retimed to the target as Paste Attributes
/// does. Only clips on the same kind of track (video or audio) take them.
pub(super) fn paste_effects(s: &mut Session, p: &Value) -> Result<Value> {
    let (kind, src, indices) = s.state.effect_clipboard.clone().ok_or_else(|| bad("effects.paste", "nothing copied"))?;
    let scale = bool_p(p, "scaleTimes").unwrap_or(true);
    let copied: Vec<filmcraft_project::EffectInstance> = indices.iter().filter_map(|i| src.effects.get(*i).cloned()).collect();
    let targets = with_links(s, &clips_p(s, p));
    let n = s.edit_sequence("Paste Effect", |q, _, _| {
        let mut n = 0;
        for c in &targets {
            let Some((tid, _)) = q.find_item(*c) else { continue };
            if q.track(tid).map(|t| t.kind).unwrap_or_default() != kind {
                continue;
            }
            let Some((_, dst)) = q.find_item_mut(*c) else { continue };
            let before = dst.clone();
            for e in &copied {
                let mut e = e.clone();
                retime_effect(&mut e, &src, &before, scale);
                let intrinsic = e.def().is_some_and(|d| d.intrinsic);
                match dst.effects.iter_mut().find(|x| intrinsic && x.effect == e.effect) {
                    Some(slot) => *slot = e,
                    None => dst.effects.push(e),
                }
            }
            if *dst != before {
                n += 1;
            }
        }
        Ok(n)
    })?;
    Ok(json!({"clips": n}))
}

pub(super) fn can_paste_keyframes(s: &Session) -> std::result::Result<(), String> {
    has_selection(s)?;
    if s.state.keyframe_clipboard.is_empty() { Err("copy keyframes in Effect Controls first".into()) } else { Ok(()) }
}

/// The parameter a keyframe reference names: an effect parameter, or a mask's.
fn key_param<'a>(e: &'a filmcraft_project::EffectInstance, param: &str, mask: Option<usize>) -> Option<&'a filmcraft_project::Param> {
    match mask {
        Some(m) => e.masks.get(m)?.param(param),
        None => e.param(param),
    }
}

/// A keyframe reference of `effects.copyKeyframes` / `effects.deleteKeyframes`:
/// `{"clip","effect","param","mask"?,"time"}`.
fn key_ref(r: &Value) -> Option<(ClipId, usize, String, Option<usize>, Tick)> {
    Some((
        ClipId(r.get("clip")?.as_u64()?),
        usize::try_from(r.get("effect")?.as_u64()?).ok()?,
        r.get("param")?.as_str()?.to_string(),
        r.get("mask").and_then(Value::as_u64).and_then(|m| usize::try_from(m).ok()),
        Tick(r.get("time")?.as_i64()?),
    ))
}

/// The keyframe references in `p["keyframes"]` (at most 100 000).
fn key_refs(p: &Value) -> Vec<(ClipId, usize, String, Option<usize>, Tick)> {
    p.get("keyframes").and_then(Value::as_array).map(|a| a.iter().take(100_000).filter_map(key_ref).collect()).unwrap_or_default()
}

/// Copy Keyframes (Cmd+C with keyframes selected in Effect Controls). Offsets are kept in
/// timeline time, so a paste onto a clip at another speed keeps the spacing you see.
pub(super) fn copy_keyframes(s: &mut Session, p: &Value) -> Result<Value> {
    let refs = key_refs(p);
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let mut found: Vec<(Tick, crate::CopiedKeyframe)> = Vec::new();
    for (clip, idx, param, mask, time) in refs {
        let Some((_, it)) = seq.find_item(clip) else { continue };
        let Some(e) = it.effects.get(idx) else { continue };
        let Some(key) = key_param(e, &param, mask).and_then(|pr| pr.keyframes.iter().find(|k| k.time == time)).cloned() else { continue };
        let instance = it.effects.iter().take(idx).filter(|x| x.effect == e.effect).count();
        // media time back to timeline time on this clip
        let speed = if it.speed.is_finite() && it.speed != 0.0 { it.speed.abs() } else { 1.0 };
        let sign = if it.reverse { -1.0 } else { 1.0 };
        let tl = Tick(((time - it.source_in).0 as f64 * sign / speed).round() as i64);
        found.push((tl, crate::CopiedKeyframe { effect: e.effect.clone(), instance, param, mask, offset: Tick::ZERO, key }));
    }
    let first = found.iter().map(|(t, _)| *t).min().ok_or_else(|| bad("effects.copyKeyframes", "no keyframes found"))?;
    let n = found.len();
    s.state.keyframe_clipboard = found
        .into_iter()
        .map(|(t, mut k)| {
            k.offset = t - first;
            k
        })
        .collect();
    Ok(json!({"keyframes": n}))
}

/// Paste Keyframes: the copied keyframes onto the selected clips' matching effects (same effect
/// and instance; a clip without that effect is skipped), the earliest at the playhead (or `time`).
pub(super) fn paste_keyframes(s: &mut Session, p: &Value) -> Result<Value> {
    let keys = s.state.keyframe_clipboard.clone();
    let at = p.get("time").and_then(Value::as_i64).map(Tick).unwrap_or_else(|| s.playhead());
    let targets = clips_p(s, p);
    let n = s.edit_sequence("Paste Keyframes", |q, _, _| {
        let mut n = 0;
        for c in &targets {
            let Some((_, it)) = q.find_item_mut(*c) else { continue };
            let speed = if it.speed.is_finite() && it.speed != 0.0 { it.speed.abs() } else { 1.0 };
            let sign = if it.reverse { -1.0 } else { 1.0 };
            let base = it.moving_source_time_at(at.max(it.start).min(it.end()));
            for k in &keys {
                let media = base + Tick((k.offset.0 as f64 * speed * sign).round() as i64);
                let idx = it.effects.iter().enumerate().filter(|(_, e)| e.effect == k.effect).nth(k.instance).map(|(i, _)| i);
                let Some(e) = idx.and_then(|i| it.effects.get_mut(i)) else { continue };
                let param = match k.mask {
                    Some(m) => e.masks.get_mut(m).and_then(|mk| mk.param_mut(&k.param)),
                    None => e.param_mut(&k.param),
                };
                let Some(param) = param else { continue };
                param.put_keyframe(media, k.key.value.clone());
                if let Some(slot) = param.keyframes.iter_mut().find(|x| x.time == media) {
                    slot.interp = k.key.interp;
                    slot.in_influence = k.key.in_influence;
                    slot.out_influence = k.key.out_influence;
                }
                n += 1;
            }
        }
        Ok(n)
    })?;
    Ok(json!({"keyframes": n}))
}

/// Delete the given keyframes (Delete in Effect Controls with keyframes selected), one undo step.
pub(super) fn delete_keyframes(s: &mut Session, p: &Value) -> Result<Value> {
    let refs = key_refs(p);
    let n = s.edit_sequence("Delete Keyframes", |q, _, _| {
        let mut n = 0;
        for (clip, idx, param, mask, time) in &refs {
            let Some((_, it)) = q.find_item_mut(*clip) else { continue };
            let Some(e) = it.effects.get_mut(*idx) else { continue };
            let pr = match mask {
                Some(m) => e.masks.get_mut(*m).and_then(|mk| mk.param_mut(param)),
                None => e.param_mut(param),
            };
            if pr.is_some_and(|pr| pr.remove_keyframe_at(*time)) {
                n += 1;
            }
        }
        Ok(n)
    })?;
    Ok(json!({"deleted": n}))
}

/// Move Effect (drag in Effect Controls): effect `from` of `clip` goes in front of effect `before`
/// (or last when `before` is absent), changing the order effects are applied in. Fixed effects
/// (Motion, Opacity…) neither move nor are moved past: they stay first.
pub(super) fn reorder_effect(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = crate::commands::clip_p(p, "clip").ok_or_else(|| bad("effects.reorder", "need `clip`"))?;
    let from = u64_p(p, "from").and_then(|i| usize::try_from(i).ok()).ok_or_else(|| bad("effects.reorder", "need `from`"))?;
    let before = u64_p(p, "before").map(|i| usize::try_from(i).unwrap_or(usize::MAX));
    let sel = s.state.selected_effect.clone();
    let moved = s.edit_sequence("Move Effect", |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or_else(|| bad("effects.reorder", "no such clip"))?;
        let fixed = |e: &filmcraft_project::EffectInstance| e.def().is_none_or(|d| d.intrinsic);
        let Some(e) = it.effects.get(from) else { return Err(bad("effects.reorder", "no such effect")) };
        // `from` indexes an effect, so `from + 1` cannot overflow
        if fixed(e)
            || before.is_some_and(|b| b == from || b == from.saturating_add(1) || it.effects.get(b).is_none_or(fixed))
            || (before.is_none() && from.saturating_add(1) == it.effects.len())
        {
            return Ok(None);
        }
        let e = it.effects.remove(from);
        let at = match before {
            Some(b) if b > from => b - 1,
            Some(b) => b,
            None => it.effects.len(),
        };
        let at = at.min(it.effects.len());
        it.effects.insert(at, e);
        Ok(Some((at, it.effects.clone())))
    })?;
    let Some((at, effects)) = moved else { return Ok(json!({"moved": false})) };
    // the selection follows the moved effect
    if sel.is_some_and(|e| e.clip == clip) {
        s.state.selected_effect = crate::EffectSel::of(clip, &effects, at);
    }
    Ok(json!({"moved": true, "index": at}))
}

/// Remove several effects of one clip (Delete in Effect Controls), one undo step. Fixed effects
/// (Motion, Opacity, Volume…) stay, as they cannot be removed.
pub(super) fn remove_effects(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = crate::commands::clip_p(p, "clip").ok_or_else(|| bad("effects.removeMany", "need `clip`"))?;
    let mut indices: Vec<usize> = p
        .get("indices")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_u64().and_then(|i| usize::try_from(i).ok())).collect())
        .unwrap_or_default();
    // highest first, so removing one does not shift the next
    indices.sort_unstable_by(|a, b| b.cmp(a));
    indices.dedup();
    let n = s.edit_sequence("Remove Effects", |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or_else(|| bad("effects.removeMany", "no such clip"))?;
        let mut n = 0;
        for i in indices {
            if it.effects.get(i).is_some_and(|e| e.def().is_some_and(|d| !d.intrinsic)) {
                it.effects.remove(i);
                n += 1;
            }
        }
        Ok(n)
    })?;
    if n > 0 {
        s.state.selected_effect = None;
    }
    Ok(json!({"removed": n}))
}
