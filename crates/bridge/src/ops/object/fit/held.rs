//! `object action=fit options.length`: turns a weapon so that its long axis
//! follows a world axis, scales it to a length and puts its origin at the
//! grip. The arithmetic is in bmcp_geom::axis.

use super::*;
use bmcp_geom::axis::{LongAxis, aim, turn};

const OPTIONS: [&str; 5] = ["length", "grip", "axis", "flip", "roll"];

pub(super) fn asked(a: &ObjectArgs) -> bool {
    OPTIONS.iter().any(|k| a.options.contains_key(*k))
}

struct Hold {
    length: f64,
    grip: f64,
    axis: String,
    to: V3,
    flip: bool,
    roll: f64,
}

impl Hold {
    fn read(a: &ObjectArgs) -> Result<Self, OpErr> {
        if let Some(other) = a.options.keys().find(|k| !OPTIONS.contains(&k.as_str())) {
            return Err(invalid(format!(
                "options.{other} does not go with a weapon's options ({})",
                OPTIONS.join(", ")
            )));
        }
        let number = |key: &str| a.options.get(key).map(Value::as_f64);
        let length = number("length")
            .flatten()
            .filter(|v| *v > 0.0)
            .ok_or_else(|| {
                invalid("options.length, the size along the long axis, is needed and must be > 0")
            })?;
        let grip = number("grip")
            .flatten()
            .filter(|v| (0.0..=1.0).contains(v))
            .ok_or_else(|| {
                invalid("options.grip is needed: where the hand closes, from 0 (butt) to 1 (tip)")
            })?;
        let roll = number("roll")
            .unwrap_or(Some(0.0))
            .ok_or_else(|| invalid("options.roll is a number of degrees"))?;
        let flip = a
            .options
            .get("flip")
            .map_or(Some(false), Value::as_bool)
            .ok_or_else(|| invalid("options.flip is true or false"))?;
        let axis = a.options.get("axis").map_or(Some("z"), Value::as_str);
        let axis = axis.unwrap_or_default().to_lowercase();
        let to = match axis.as_str() {
            "x" => [1.0, 0.0, 0.0],
            "-x" => [-1.0, 0.0, 0.0],
            "y" => [0.0, 1.0, 0.0],
            "-y" => [0.0, -1.0, 0.0],
            "z" => [0.0, 0.0, 1.0],
            "-z" => [0.0, 0.0, -1.0],
            _ => {
                return Err(invalid(
                    "options.axis, where the tip points, is x, -x, y, -y, z (default) or -z",
                ));
            }
        };
        Ok(Self {
            length,
            grip,
            axis,
            to,
            flip,
            roll,
        })
    }
}

pub(super) fn run(py: Python<'_>, a: &ObjectArgs, objs: &[Obj<'_>]) -> OpResult {
    let hold = Hold::read(a)?;
    object_mode(py)?;
    update(py);
    let (tops, all, rigs) = model(py, objs)?;
    if let Some(rig) = rigs.first() {
        return Err(invalid(format!(
            "'{}' is a skeleton: options.length is for models without one",
            rig.string("name")?
        )));
    }
    for o in &all {
        check_static(o)?;
    }
    let solid = with_geometry(py, &all)?;
    let points = points(py, &solid)?;
    if points.is_empty() {
        return Err(invalid(format!("{} has no geometry to fit", names(&tops))));
    }
    let long = LongAxis::of(&points, hold.to, hold.flip).ok_or_else(|| {
        invalid(format!(
            "{} is not longer in one direction than in the others: turn it with transform and use options.height or options.width",
            names(&tops)
        ))
    })?;
    let k = hold.length / long.length();
    let from = long.at(hold.grip);
    let to = a.location.unwrap_or(from);
    let linear = aim(long.axis, hold.to, hold.roll).map(|row| row.map(|v| v * k));
    let (lo, hi) = bounding(points.iter().map(|p| {
        let d = turn(&linear, std::array::from_fn(|i| p[i] - from[i]));
        std::array::from_fn(|i| to[i] + d[i])
    }))
    .ok_or_else(|| invalid("the model has no size"))?;
    let change = Change { linear, from, to };
    let (now, notes) = place_model(py, a, &tops, &solid, &change, [lo, hi], false)?;

    let [butt, tip] = long.spread.map(|s| s * k);
    let which = if long.told_apart {
        format!(
            "The tip is the {} end (on average {} from the axis, the butt {})",
            if tip > butt { "wider" } else { "narrower" },
            num(tip),
            num(butt)
        )
    } else {
        format!(
            "Both ends are as wide, so the tip is the one that pointed {} {}",
            if hold.flip { "away from" } else { "towards" },
            hold.axis
        )
    };
    with_notes(
        notes,
        Ok(Reply {
            text: format!(
                "Fitted {}: scaled by {}, {} long with the tip towards {}, now {}, origin at the grip {}. {which}; look, and use options.flip={} if it is the other one. Rotation and scale stay on the object; action=apply puts them into the data.",
                names(&tops),
                num(k),
                num(hold.length),
                hold.axis,
                v3(&now),
                v3(&to),
                // Without a wider end, flip turns over what is there now.
                !(long.told_apart && hold.flip)
            ),
            data: Some(json!({
                "objects": tops.iter().map(|o| o.string("name")).collect::<PyResult<Vec<_>>>()?,
                "factor": k,
                "size": now.map(r6),
                "origin": j3(&to),
                "axis": hold.axis,
                "spread": {"butt": r6(butt), "tip": r6(tip)},
            })),
            blobs: Vec::new(),
        }),
    )
}
