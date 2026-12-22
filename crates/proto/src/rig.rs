//! Arguments of the `rig` tool: skeletons, and the skin weights of the meshes
//! bound to them.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum RigAction {
    /// Read only: vertices and weight per bone, and what is wrong (unweighted,
    /// not normalised, too many influences, groups without a bone). With
    /// select, which bones pull that region.
    #[default]
    Report,
    /// Read only: how much a clip stretches the edges of the selection. A
    /// region that moves as one rigid piece stays at 1.
    Stretch,
    /// Make the weights of each vertex add up to 1.
    Normalize,
    /// Keep the strongest `max_influences` bones per vertex.
    Limit,
    /// Give the selected vertices to bone `to`, by `weight` (1 = only that
    /// bone), blended in over `falloff`.
    Assign,
    /// Take `bones` off the selected vertices, or every bone but `keep`, and
    /// share their weight among the bones left.
    Remove,
    /// Copy the weights of the nearest surface of the mesh `source`.
    Transfer,
    /// Turn `bones` into deforming bones or not (`enabled`). Turning off
    /// drops their weight and shares it among the bones left.
    Deform,
    /// Delete `bones`: their weight, children and attached objects go to `to`,
    /// their animation channels are removed.
    Merge,
    /// Bend the mesh itself in the rest pose, to close hands that have no
    /// finger bones: `bones` are the hands, `curl` says how. Weights stay.
    Curl,
    /// Make an armature named `armature` with `new_bones`. Its origin is the
    /// origin of the world.
    Create,
    /// Add `new_bones` to the armature in `objects`.
    AddBones,
    /// Bind the meshes in `objects` to `armature`: wholly to the bone `to`, or
    /// else with automatic weights from the distance to every deforming bone.
    /// They stay where they are.
    Bind,
}

impl RigAction {
    /// The actions that came after the first version of the tool, by name.
    pub const SKELETON: [&str; 3] = ["create", "add_bones", "bind"];

    pub fn is_skeleton(self) -> bool {
        matches!(self, Self::Create | Self::AddBones | Self::Bind)
    }
}

/// A bone to make. Positions are in world space, in the rest pose.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RigBone {
    pub name: String,
    /// Another new bone, in any order, or one of the armature.
    #[serde(default)]
    pub parent: Option<String>,
    /// Where it starts and turns. Default: the tail of its parent, connected
    /// to it.
    #[serde(default)]
    pub head: Option<[f64; 3]>,
    pub tail: [f64; 3],
    /// False for a bone that holds no weight, such as a root or the grip of a
    /// weapon (default true).
    #[serde(default)]
    pub deform: Option<bool>,
}

/// How to bend. Distances are in lengths of the hand bone from its head, so
/// the same values suit both hands and any size.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RigCurl {
    /// Degrees from the start to the end of the bend (default 125).
    #[serde(default)]
    pub angle: Option<f64>,
    /// Where the bend starts: the knuckles (default 0.55).
    #[serde(default)]
    pub start: Option<f64>,
    /// Where it ends; the rest goes on straight. Default: the furthest vertex.
    #[serde(default)]
    pub end: Option<f64>,
    /// World direction to bend towards: the palm. Default: [0, 0, -1], for a
    /// T-pose with the palms down.
    #[serde(default)]
    pub direction: Option<[f64; 3]>,
    /// Degrees to tilt the start, so it comes earlier on the side of `toward`.
    #[serde(default)]
    pub start_tilt: f64,
    /// The same for the end.
    #[serde(default)]
    pub end_tilt: f64,
    /// World direction of the side that bends earlier, usually the little
    /// finger. Needed with a tilt.
    #[serde(default)]
    pub toward: Option<[f64; 3]>,
    /// Vertices that stay still, such as the thumb.
    #[serde(default)]
    pub keep: Option<RigSelect>,
    /// Vertex group that stays still where its weight is over 0.5.
    #[serde(default)]
    pub keep_group: Option<String>,
}

/// The part of space beyond a point on the line between two bones.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RigAbove {
    /// Bone whose head is 0.
    pub from: String,
    /// Bone whose head is 1.
    pub to: String,
    /// Where the region starts, as a fraction of the way (default 0).
    #[serde(default)]
    pub at: f64,
    /// Where it ends, as the same fraction. Default: no end.
    #[serde(default)]
    pub until: Option<f64>,
    /// World direction to measure along, e.g. [0, 0, 1] for height only.
    /// Default: the line between the bones.
    #[serde(default)]
    pub direction: Option<[f64; 3]>,
}

/// Which vertices to act on, in the rest pose. A vertex must match all of the
/// criteria given.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RigSelect {
    /// World box [[min x, y, z], [max x, y, z]].
    #[serde(default)]
    pub bounds: Option<[[f64; 3]; 2]>,
    /// Vertex indices (one mesh only).
    #[serde(default)]
    pub indices: Option<Vec<usize>>,
    /// Vertices weighted to any of these bones.
    #[serde(default)]
    pub bones: Vec<String>,
    /// With bones: the least weight that counts (default: any).
    #[serde(default)]
    pub min_weight: Option<f64>,
    #[serde(default)]
    pub above: Option<RigAbove>,
    /// Only vertices without any deforming weight.
    #[serde(default)]
    pub unweighted: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RigArgs {
    #[serde(default)]
    pub action: RigAction,
    /// Skinned meshes, or their armature for all of its meshes: names or
    /// globs. deform and merge always cover every mesh of the armature. For
    /// bind: the meshes to bind.
    #[serde(default)]
    pub objects: Vec<String>,
    /// Bone names or globs.
    #[serde(default)]
    pub bones: Vec<String>,
    /// For create: the name of the new armature. For bind: the armature.
    #[serde(default)]
    pub armature: Option<String>,
    /// For create and add_bones.
    #[serde(default)]
    pub new_bones: Vec<RigBone>,
    /// For bind: do it even if a mesh is already bound or has weights, which
    /// are lost.
    #[serde(default)]
    pub replace: bool,
    /// For remove: the only bones that may stay.
    #[serde(default)]
    pub keep: Vec<String>,
    /// The bone that receives: for assign and merge, the target; for remove
    /// and deform, where vertices left with no weight go (default: the
    /// nearest deforming ancestor of the bone they lost); for bind, the only
    /// bone that moves the meshes.
    #[serde(default)]
    pub to: Option<String>,
    /// Default: every vertex.
    #[serde(default)]
    pub select: Option<RigSelect>,
    /// For assign: 0-1 (default 1).
    #[serde(default)]
    pub weight: Option<f64>,
    /// For assign with select.above: width of the blend, as the same fraction.
    #[serde(default)]
    pub falloff: Option<f64>,
    /// For limit and report (default 4).
    #[serde(default)]
    pub max_influences: Option<usize>,
    /// For limit: also drop weights below this.
    #[serde(default)]
    pub threshold: Option<f64>,
    /// For transfer: the mesh to copy from, in the same place and with the
    /// same bone names.
    #[serde(default)]
    pub source: Option<String>,
    /// For deform: true or false.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// For stretch: the action to play (default: the current one).
    #[serde(default)]
    pub clip: Option<String>,
    /// For stretch: frames to sample over the clip (default 24, max 250).
    #[serde(default)]
    pub samples: Option<usize>,
    /// For curl.
    #[serde(default)]
    pub curl: Option<RigCurl>,
    /// Report what would change, without changing it.
    #[serde(default)]
    pub dry_run: bool,
}

impl RigArgs {
    /// True when the call changes the scene.
    pub fn mutates(&self) -> bool {
        !self.dry_run && !matches!(self.action, RigAction::Report | RigAction::Stretch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BatchStep;
    use serde_json::json;

    fn args(v: serde_json::Value) -> RigArgs {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn only_edits_mutate() {
        assert!(!args(json!({"objects": ["Body"]})).mutates());
        assert!(!args(json!({"action": "stretch"})).mutates());
        assert!(args(json!({"action": "merge"})).mutates());
        assert!(args(json!({"action": "curl"})).mutates());
        for action in RigAction::SKELETON {
            let a = args(json!({"action": action}));
            assert!(a.mutates() && a.action.is_skeleton());
        }
        assert!(!RigAction::Curl.is_skeleton());
        assert!(!args(json!({"action": "merge", "dry_run": true})).mutates());
    }

    /// The server checks the names of the arguments, not what is inside them.
    #[test]
    fn misspelt_nested_fields_are_refused() {
        for bad in [
            json!({"select": {"bone": ["Head"]}}),
            json!({"select": {"above": {"from": "Neck", "to": "Head", "untli": 1}}}),
            json!({"new_bones": [{"name": "A", "tail": [0, 0, 1], "parnet": "B"}]}),
            json!({"curl": {"keep_gruop": "Thumb"}}),
            json!({"curl": {"keep": {"bound": []}}}),
        ] {
            assert!(
                serde_json::from_value::<RigArgs>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn runs_as_a_batch_step() {
        let step: BatchStep =
            serde_json::from_value(json!({"op": "rig", "args": {"action": "normalize"}})).unwrap();
        assert!(
            step.to_op()
                .is_ok_and(|op| op.name() == "rig" && op.mutates())
        );
    }
}
