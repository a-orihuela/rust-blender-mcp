//! `rig action=attach` and `held`: what a character carries. hold.py reads
//! and places; this plays the clip and says what is wrong.

use super::*;
use crate::ops::repair::{NAMES, run_source};
use bmcp_proto::RigHold;
use pyo3::types::PyDict;

const HOLD: &str = include_str!("hold.py");
/// Below the ground, or inside the body, by less than this share of the
/// height of the character is not worth a warning.
const SLACK: f64 = 0.01;

pub(super) fn check(a: &RigArgs) -> Result<(), OpErr> {
    use RigAction::{Attach, Held};
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(invalid(msg)) };
    let act = a.action;
    need(
        a.hold.is_none() || matches!(act, Attach | Held),
        "hold is for attach",
    )?;
    if !matches!(act, Attach | Held) {
        return Ok(());
    }
    need(a.select.is_none(), "attach and held take no select")?;
    need(
        !a.objects.is_empty(),
        "objects is needed: what to hang from the bone, or for held the armature too",
    )?;
    if act == Held {
        return need(
            a.hold.as_ref().is_none_or(|h| {
                h.aim.is_none() && h.offset.is_none() && h.frame.is_none() && h.roll == 0.0
            }),
            "held only measures: of hold it takes axis, where the tip is",
        );
    }
    need(
        a.armature.is_some() && a.to.is_some(),
        "attach needs armature and `to`, the bone that carries, such as the hand",
    )?;
    let hold = a.hold.clone().unwrap_or_default();
    need(
        a.clip.is_none() || a.hold.is_some(),
        "clip goes with hold, which places the object in a frame of it",
    )?;
    need(
        hold.frame.is_none() || a.clip.is_some(),
        "hold.frame needs clip",
    )?;
    need(
        hold.aim
            .is_none_or(|v| v.iter().map(|c| c * c).sum::<f64>() > 1e-12),
        "hold.aim has no direction",
    )
}

fn axis(hold: &RigHold) -> Result<V3, OpErr> {
    let name = hold.axis.as_deref().unwrap_or("z").to_lowercase();
    let (sign, letter) = match name.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, name.as_str()),
    };
    let at = ["x", "y", "z"]
        .iter()
        .position(|l| *l == letter)
        .ok_or_else(|| invalid("hold.axis is x, -x, y, -y, z (default) or -z"))?;
    let mut out = [0.0; 3];
    out[at] = sign;
    Ok(out)
}

/// hold.py with the body of a rig read.
struct Helper<'py> {
    scope: Bound<'py, PyDict>,
    body: Obj<'py>,
}

impl<'py> Helper<'py> {
    fn new(py: Python<'py>, rig: &Rig<'py>) -> Result<Self, OpErr> {
        let scope = PyDict::new(py);
        run_source(py, NAMES, &scope)?;
        run_source(py, HOLD, &scope)?;
        let meshes = bound_meshes(py, &rig.data)?;
        let body = Self::find(&scope, "Body")?.call1((&rig.arm, meshes))?;
        Ok(Self { scope, body })
    }

    fn find(scope: &Bound<'py, PyDict>, name: &str) -> Result<Obj<'py>, OpErr> {
        scope
            .get_item(name)?
            .ok_or_else(|| invalid("the helper of hold is missing"))
    }

    fn get(&self, name: &str) -> Result<Obj<'py>, OpErr> {
        Self::find(&self.scope, name)
    }

    fn json(&self, value: &Obj<'py>) -> Result<Value, OpErr> {
        let text: String = value
            .py()
            .import("json")?
            .call_method1("dumps", (value,))?
            .extract()?;
        serde_json::from_str(&text).map_err(|e| invalid(format!("the helper of hold: {e}")))
    }
}

fn numbers(v: &Value, places: i32) -> String {
    let k = 10f64.powi(places);
    let list: Vec<String> = v
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| num((x.as_f64().unwrap_or_default() * k).round() / k))
        .collect();
    format!("[{}]", list.join(", "))
}

fn describe_offset(v: &Value) -> String {
    let scale = v["scale"][0].as_f64().unwrap_or(1.0);
    format!(
        "in the game (glTF axes, under the node of '{}'): position {}, rotation {} degrees in YXZ order as Godot has it, scale {}",
        v["bone"].as_str().unwrap_or_default(),
        numbers(&v["position"], 4),
        numbers(&v["rotation_degrees"], 2),
        num((scale * 1e4).round() / 1e4),
    )
}

/// The objects that hang from no other of the list.
fn tops<'py>(objs: Vec<Obj<'py>>) -> Result<Vec<Obj<'py>>, OpErr> {
    let listed: HashSet<usize> = objs.iter().map(pointer).collect::<PyResult<_>>()?;
    let mut out = Vec::new();
    for o in objs {
        let (mut up, mut hangs) = (o.opt("parent")?, false);
        while let Some(p) = up {
            hangs |= listed.contains(&pointer(&p)?);
            up = p.opt("parent")?;
        }
        if !hangs {
            out.push(o);
        }
    }
    Ok(out)
}

fn seek(playback: &Playback<'_>, frame: f64) -> Result<(), OpErr> {
    playback.scene.call_method(
        "frame_set",
        (frame.floor() as i64,),
        Some(&kwargs!(playback.scene.py(), "subframe" => frame - frame.floor())),
    )?;
    Ok(())
}

/// Runs `f` with the armature in its rest pose.
fn at_rest<T>(
    py: Python<'_>,
    rig: &Rig<'_>,
    f: impl FnOnce() -> Result<T, OpErr>,
) -> Result<T, OpErr> {
    let was = rig.data.string("pose_position")?;
    rig.data.setattr("pose_position", "REST")?;
    update(py);
    let out = f();
    rig.data.setattr("pose_position", was)?;
    update(py);
    out
}

fn range(action: &Obj<'_>) -> Result<[f64; 2], OpErr> {
    Ok(action
        .g("frame_range")?
        .call_method0("to_tuple")?
        .extract()?)
}

pub(super) fn attach(py: Python<'_>, a: &RigArgs) -> OpResult {
    let arm = lookup::object(py, a.armature.as_deref().unwrap_or_default())?;
    if arm.string("type")? != "ARMATURE" {
        return Err(invalid(format!(
            "'{}' is not an armature",
            arm.string("name")?
        )));
    }
    let rig = Rig::read(arm)?;
    let bone = rig.bones[rig.bone(a.to.as_deref().unwrap_or_default())?]
        .name
        .clone();
    let objs = tops(lookup::objects(py, &a.objects)?)?;
    for o in &objs {
        let name = o.string("name")?;
        if armature_of(o)?.is_some() {
            return Err(invalid(format!(
                "'{name}' is bound to an armature, whose weights move it already"
            )));
        }
        let mut up = Some(rig.arm.clone());
        while let Some(p) = up {
            if pointer(&p)? == pointer(o)? {
                return Err(invalid(format!(
                    "'{}' hangs from '{name}', so '{name}' cannot hang from it",
                    rig.name
                )));
            }
            up = p.opt("parent")?;
        }
    }
    let helper = Helper::new(py, &rig)?;
    let mut data = Vec::new();
    let mut lines = Vec::new();
    let mut tie = || -> Result<(), OpErr> {
        for o in &objs {
            let world = match &a.hold {
                None => o.g("matrix_world")?.call_method0("copy")?,
                Some(h) => {
                    let how = PyDict::new(py);
                    how.set_item("axis", axis(h)?.to_vec())?;
                    how.set_item("aim", h.aim.map(|v| v.to_vec()))?;
                    how.set_item("roll", h.roll)?;
                    how.set_item("offset", h.offset.unwrap_or_default().to_vec())?;
                    helper
                        .get("target")?
                        .call1((&rig.arm, &helper.body, o, &bone, how))?
                }
            };
            if !a.dry_run {
                helper.get("tie")?.call1((&rig.arm, o, &bone, &world))?;
                update(py);
                let now: Vec<Vec<f64>> = matrix(o)?;
                let want: Vec<Vec<f64>> = world.extract()?;
                let size = want.iter().flatten().fold(1.0f64, |m, v| m.max(v.abs()));
                if now
                    .iter()
                    .flatten()
                    .zip(want.iter().flatten())
                    .any(|(x, y)| (x - y).abs() > 1e-4 * size)
                {
                    return Err(invalid(format!(
                        "'{}' did not stay where it was put: a constraint, a driver, an animation of its own or a skewed scale moves it",
                        o.string("name")?
                    )));
                }
            }
            let name = o.string("name")?;
            let place: V3 = {
                let w: Vec<Vec<f64>> = world.extract()?;
                std::array::from_fn(|i| w[i][3])
            };
            lines.push(format!(
                "{name}: hangs from '{bone}', origin at {} in this pose",
                vec3(place.map(|c| c as f32))
            ));
            let mut entry = json!({"name": name, "bone": bone, "origin": place});
            if !a.dry_run {
                let at = helper.json(&helper.get("offset")?.call1((&rig.arm, o, &bone))?)?;
                lines.push(format!("  {}", describe_offset(&at)));
                entry["offset"] = at;
            }
            data.push(entry);
        }
        Ok(())
    };
    match (&a.hold, a.clip.as_deref()) {
        (None, _) => tie()?,
        (Some(_), None) => at_rest(py, &rig, tie)?,
        (Some(h), Some(clip)) => {
            let (playback, action) = Playback::start(py, &rig, Some(clip))?;
            let done = range(&action).and_then(|[from, to]| {
                let frame = h.frame.unwrap_or((from + to) / 2.0);
                if frame < from || frame > to {
                    return Err(invalid(format!(
                        "hold.frame {} is outside '{clip}', which goes from {} to {}",
                        num(frame),
                        num(from),
                        num(to)
                    )));
                }
                seek(&playback, frame)?;
                tie()
            });
            playback.restore();
            done?;
        }
    }
    let how = match (&a.hold, &a.clip) {
        (None, _) => "Where they were in the pose shown.",
        (_, None) => "Placed in the rest pose.",
        _ => "Placed in the frame asked of the clip.",
    };
    Ok(Reply {
        text: format!(
            "attach to '{}'{}:\n{}\n{how} Check it in motion: rig action=held objects=[{}] clip=<clip>, and look view=frames.",
            rig.name,
            if a.dry_run {
                " (dry run, nothing changed)"
            } else {
                ""
            },
            lines.join("\n"),
            rig.name,
        ),
        data: Some(
            json!({"action": "attach", "armature": rig.name, "dry_run": a.dry_run, "objects": data}),
        ),
        ..Default::default()
    })
}

/// The objects asked for that hang from bones, and the armature they share.
fn hanging<'py>(py: Python<'py>, a: &RigArgs) -> Result<(Obj<'py>, Vec<Obj<'py>>), OpErr> {
    let mut arm: Option<Obj<'py>> = None;
    let mut out: Vec<Obj<'py>> = Vec::new();
    let mut take = |rig: Obj<'py>, o: Option<Obj<'py>>| -> Result<(), OpErr> {
        if let Some(first) = &arm
            && pointer(first)? != pointer(&rig)?
        {
            return Err(invalid(
                "the objects hang from different armatures: call held once for each",
            ));
        }
        arm = Some(rig);
        if let Some(o) = o {
            let at = pointer(&o)?;
            for known in &out {
                if pointer(known)? == at {
                    return Ok(());
                }
            }
            out.push(o);
        }
        Ok(())
    };
    let carried = |o: &Obj<'py>| -> PyResult<bool> { Ok(o.string("parent_type")? == "BONE") };
    for o in lookup::objects(py, &a.objects)? {
        if o.string("type")? == "ARMATURE" {
            take(o.clone(), None)?;
            for c in o.g("children")?.each()? {
                if carried(&c)? {
                    take(o.clone(), Some(c))?;
                }
            }
            continue;
        }
        let mut at = Some(o.clone());
        while let Some(x) = &at {
            if carried(x)? {
                break;
            }
            at = x.opt("parent")?;
        }
        let Some(x) = at else {
            return Err(invalid(format!(
                "'{}' hangs from no bone: rig action=attach hangs it",
                o.string("name")?
            )));
        };
        let rig = x
            .opt("parent")?
            .ok_or_else(|| invalid("it hangs from nothing"))?;
        take(rig, Some(x))?;
    }
    let arm = arm.ok_or_else(|| invalid("no object given"))?;
    if out.is_empty() {
        return Err(invalid(format!(
            "nothing hangs from a bone of '{}': rig action=attach hangs a weapon from its hand",
            arm.string("name")?
        )));
    }
    Ok((arm, out))
}

/// What one object does through the poses, the first of them the rest pose.
fn judge(item: &Value, armature: &str, height: f64) -> (Vec<String>, Vec<Value>) {
    let f = |v: &Value| v.as_f64().unwrap_or_default();
    let name = item["name"].as_str().unwrap_or_default();
    let bone = item["offset"]["bone"].as_str().unwrap_or_default();
    let poses: &[Value] = item["poses"].as_array().map_or(&[], Vec::as_slice);
    let (mut lines, mut faults) = (Vec::new(), Vec::new());
    let mut warn = |text: String, data: Value| {
        lines.push(format!("  WARN  {text}"));
        faults.push(data);
    };
    let frame = |p: &Value| match p["frame"].as_f64() {
        Some(n) => format!("frame {}", num((n * 100.0).round() / 100.0)),
        None => "the rest pose".to_owned(),
    };
    let (gap, reach) = (f(&item["gap"]), f(&item["reach"]));
    let hand = item["hand"] == true;
    if hand && gap > reach {
        // In the other hand in some pose: it was placed there, on this bone.
        let near = poses.iter().find_map(|p| {
            item["others"].as_object()?.iter().find_map(|(other, r)| {
                (f(&p["gaps"][other]) <= f(r)).then(|| (other.clone(), frame(p)))
            })
        });
        match near {
            Some((other, when)) => warn(
                format!(
                    "on the wrong hand: it hangs from '{bone}', {} away, and is in '{other}' in {when}: rig action=attach objects=[{name}] armature={armature} to={other} hold={{}}",
                    num(gap)
                ),
                json!({"fault": "wrong_hand", "bone": bone, "in": other, "gap": gap}),
            ),
            None => warn(
                format!(
                    "it floats {} away from the middle of '{bone}', which reaches {}: rig action=attach with hold puts its origin there",
                    num(gap),
                    num(reach)
                ),
                json!({"fault": "floating", "bone": bone, "gap": gap}),
            ),
        }
    }
    let low: Vec<&Value> = poses
        .iter()
        .filter(|p| f(&p["below"]) > SLACK * height)
        .collect();
    if let Some(worst) = low
        .iter()
        .max_by(|a, b| f(&a["below"]).total_cmp(&f(&b["below"])))
    {
        warn(
            format!(
                "it goes {} below the ground, in {} of {} poses, most in {}",
                num(f(&worst["below"])),
                low.len(),
                poses.len(),
                frame(worst)
            ),
            json!({"fault": "ground", "below": worst["below"], "poses": low.len(), "frame": worst["frame"]}),
        );
    }
    let cut: Vec<&Value> = poses.iter().filter(|p| f(&p["cut"]) > 0.0).collect();
    if let Some(worst) = cut
        .iter()
        .max_by(|a, b| f(&a["cut"]).total_cmp(&f(&b["cut"])))
    {
        let text = format!(
            "{} of its faces cut into the body besides the limb that carries it, in {} of {} poses, most in {}",
            num(f(&worst["cut"])),
            cut.len(),
            poses.len(),
            frame(worst)
        );
        // Seldom avoidable while walking, so for the eye to judge.
        lines.push(format!("  look  {text}"));
    }
    if hand {
        // From straight up.
        let lean = |p: &Value| f(&p["tip"][2]).clamp(-1.0, 1.0).acos().to_degrees();
        let clip = poses.get(1..).unwrap_or_default();
        let round = |v: f64| num(v.round());
        let mut text = format!(
            "  its tip leans {} degrees from straight up in the rest pose",
            poses.first().map_or_else(String::new, |p| round(lean(p)))
        );
        if !clip.is_empty() {
            let lo = clip.iter().map(lean).fold(f64::INFINITY, f64::min);
            let hi = clip.iter().map(lean).fold(0.0, f64::max);
            text.push_str(&format!(", {} to {} in the clip", round(lo), round(hi)));
        }
        lines.push(text);
        lines.push(format!(
            "  its origin is {} from the middle of the hand",
            num((f(&item["origin"]) * 1e4).round() / 1e4)
        ));
    }
    (lines, faults)
}

pub(super) fn held(py: Python<'_>, a: &RigArgs) -> OpResult {
    let samples = a.samples.unwrap_or(DEFAULT_SAMPLES);
    if !(1..=MAX_SAMPLES).contains(&samples) {
        return Err(invalid(format!("samples goes from 1 to {MAX_SAMPLES}")));
    }
    let (arm, objs) = hanging(py, a)?;
    let rig = Rig::read(arm)?;
    let helper = Helper::new(py, &rig)?;
    let tip = axis(&a.hold.clone().unwrap_or_default())?;
    let mut items = Vec::new();
    for o in &objs {
        let item = helper
            .get("Item")?
            .call1((&rig.arm, &helper.body, o, tip.to_vec()))?;
        if !item.g("tree")?.is_none() {
            items.push(item);
        }
    }
    if items.is_empty() {
        return Err(invalid("what hangs from the bones has no faces to measure"));
    }
    let points = helper.body.g("points")?;
    if points.len()? == 0 {
        return Err(invalid(format!("no mesh is bound to '{}'", rig.name)));
    }
    let lowest = |v: &Obj<'_>, what: &str| -> PyResult<f64> {
        v.get_item((pyo3::types::PySlice::full(py), 2))?
            .call_method0(what)?
            .extract()
    };
    let ground = lowest(&points, "min")?;
    let height = lowest(&points, "max")? - ground;
    let look = |frame: Option<f64>| -> Result<(), OpErr> {
        let posed = helper.body.call_method0("posed")?;
        for item in &items {
            item.call_method1("look", (frame, &posed, ground))?;
        }
        Ok(())
    };
    at_rest(py, &rig, || look(None))?;
    let playing = rig
        .arm
        .opt("animation_data")?
        .map(|d| d.opt("action"))
        .transpose()?
        .flatten();
    let clip = if a.clip.is_some() || playing.is_some() {
        let (playback, action) = Playback::start(py, &rig, a.clip.as_deref())?;
        let done = range(&action).and_then(|[from, to]| {
            for i in 0..samples {
                let t = i as f64 / (samples.max(2) - 1) as f64;
                let frame = from + (to - from) * t;
                seek(&playback, frame)?;
                look(Some(frame))?;
            }
            Ok(())
        });
        let name = action.string("name")?;
        playback.restore();
        done?;
        Some(name)
    } else {
        None
    };
    let (mut lines, mut data) = (Vec::new(), Vec::new());
    let mut wrong = 0;
    for item in &items {
        let mut r = helper.json(&item.call_method0("result")?)?;
        let (more, faults) = judge(&r, &rig.name, height);
        wrong += faults.len();
        lines.push(format!(
            "{} on '{}':{}",
            r["name"].as_str().unwrap_or_default(),
            r["offset"]["bone"].as_str().unwrap_or_default(),
            if faults.is_empty() { " ok" } else { "" }
        ));
        lines.extend(more);
        lines.push(format!("  {}", describe_offset(&r["offset"])));
        r["faults"] = json!(faults);
        data.push(r);
    }
    lines.push(match &clip {
        Some(name) => format!(
            "The rest pose and {samples} frame(s) of '{name}'; {wrong} thing(s) to repair. Judge the grip itself by eye: look view=frames."
        ),
        None => format!(
            "The rest pose only: '{}' plays no action, name one in clip.",
            rig.name
        ),
    });
    Ok(Reply {
        text: format!("held by '{}':\n{}", rig.name, lines.join("\n")),
        data: Some(json!({"action": "held", "armature": rig.name, "clip": clip, "objects": data})),
        ..Default::default()
    })
}
