//! New bones for an armature: what `rig action=create` and `add_bones` check
//! and work out before Blender is touched.

use crate::{V3, len, sub};
use std::collections::{HashMap, HashSet};

/// Blender keeps 63 bytes of a name and cuts the rest.
pub const MAX_NAME: usize = 63;
/// Blender deletes bones without length, without saying so.
const MIN_LENGTH: f64 = 1e-5;

/// A bone as it was asked for.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    pub name: String,
    pub parent: Option<String>,
    /// None: at the tail of the parent, connected to it.
    pub head: Option<V3>,
    pub tail: V3,
}

/// A bone ready to be made.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Its place in the request.
    pub index: usize,
    pub head: V3,
    pub connected: bool,
}

/// The new bones in an order that has every parent before its children.
/// `existing` are the bones already there, with their tails.
pub fn plan(existing: &[(&str, V3)], wanted: &[Wanted]) -> Result<Vec<Placed>, String> {
    let mut tails: HashMap<&str, V3> = existing.iter().copied().collect();
    let mut names = HashSet::new();
    for w in wanted {
        let name = w.name.as_str();
        if name.trim().is_empty() {
            return Err("a bone has no name".into());
        }
        if name.len() > MAX_NAME {
            return Err(format!(
                "the bone name '{name}' is too long: Blender keeps {MAX_NAME} bytes"
            ));
        }
        if tails.contains_key(name) {
            return Err(format!("there is already a bone named '{name}'"));
        }
        if !names.insert(name) {
            return Err(format!("the bone '{name}' is given twice"));
        }
        if !w
            .head
            .iter()
            .flatten()
            .chain(&w.tail)
            .all(|c| c.is_finite())
        {
            return Err(format!(
                "the bone '{name}' has a coordinate that is not a number"
            ));
        }
    }
    for w in wanted {
        match &w.parent {
            Some(p) if !names.contains(p.as_str()) && !tails.contains_key(p.as_str()) => {
                return Err(format!(
                    "the parent of '{}', '{p}', is neither a new bone nor one of the armature",
                    w.name
                ));
            }
            None if w.head.is_none() => {
                return Err(format!(
                    "'{}' needs a head: only a bone with a parent can go without, and then starts at its tail",
                    w.name
                ));
            }
            _ => {}
        }
    }
    let mut out: Vec<Placed> = Vec::with_capacity(wanted.len());
    let mut left: Vec<usize> = (0..wanted.len()).collect();
    while !left.is_empty() {
        let before = left.len();
        let mut later = Vec::new();
        for index in left {
            let w = &wanted[index];
            let from = match &w.parent {
                None => None,
                Some(p) => match tails.get(p.as_str()) {
                    Some(tail) => Some(*tail),
                    None => {
                        later.push(index);
                        continue;
                    }
                },
            };
            let head = w.head.or(from).unwrap_or_default();
            if len(sub(w.tail, head)) < MIN_LENGTH {
                return Err(format!(
                    "the bone '{}' has no length: its head and tail are in the same place",
                    w.name
                ));
            }
            tails.insert(&w.name, w.tail);
            out.push(Placed {
                index,
                head,
                connected: w.head.is_none(),
            });
        }
        if later.len() == before {
            let names: Vec<&str> = later.iter().map(|i| wanted[*i].name.as_str()).collect();
            return Err(format!(
                "these bones hang from each other in a loop: {}",
                names.join(", ")
            ));
        }
        left = later;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bone(name: &str, parent: Option<&str>, head: Option<V3>, tail: V3) -> Wanted {
        Wanted {
            name: name.into(),
            parent: parent.map(Into::into),
            head,
            tail,
        }
    }

    #[test]
    fn parents_come_first_and_give_the_head() {
        let up = |z| [0.0, 0.0, z];
        let plan = plan(
            &[("Root", up(1.0))],
            &[
                bone("Head", Some("Spine"), None, up(3.0)),
                bone("Spine", Some("Root"), None, up(2.0)),
                bone("Prop", None, Some(up(5.0)), up(6.0)),
            ],
        )
        .unwrap();
        let got: Vec<_> = plan
            .iter()
            .map(|p| (p.index, p.head, p.connected))
            .collect();
        assert_eq!(
            got,
            [(1, up(1.0), true), (2, up(5.0), false), (0, up(2.0), true)]
        );
    }

    #[test]
    fn what_blender_would_change_in_silence_is_refused() {
        let (o, up) = (Some([0.0; 3]), [0.0, 0.0, 1.0]);
        for (wanted, why) in [
            (vec![bone("Root", None, o, up)], "already"),
            (
                vec![bone("A", None, o, up), bone("A", None, o, up)],
                "twice",
            ),
            (vec![bone(" ", None, o, up)], "no name"),
            (vec![bone(&"é".repeat(32), None, o, up)], "too long"),
            (vec![bone("A", None, o, [0.0; 3])], "no length"),
            (vec![bone("A", Some("Root"), None, up)], "no length"),
            (
                vec![bone("A", None, o, [0.0, f64::NAN, 1.0])],
                "not a number",
            ),
            (vec![bone("A", None, None, up)], "needs a head"),
            (vec![bone("A", Some("Rot"), o, up)], "'Rot'"),
            (vec![bone("A", Some("A"), o, up)], "loop: A"),
            (
                vec![bone("A", Some("B"), o, up), bone("B", Some("A"), o, up)],
                "loop: A, B",
            ),
        ] {
            let err = plan(&[("Root", up)], &wanted).unwrap_err();
            assert!(err.contains(why), "expected '{why}': {err}");
        }
    }
}
