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
    /// Store the vertices of `select` as the vertex group `group`, which is
    /// not a bone: for select.group, curl.keep_group and look shading=weights.
    Mask,
    /// Delete the mask `group`.
    RemoveMask,
    /// Hang `objects` (a weapon, a hat) from the bone `to` of `armature`,
    /// where they are now or placed by `hold`. The reply gives the offset for
    /// a game that attaches them itself.
    Attach,
    /// Read only: what hangs from bones, in the rest pose and through `clip`:
    /// whether it is in its hand or in the other one, where its tip points,
    /// and the frames where it sinks into the ground or the body.
    Held,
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

/// Where to put what a bone carries. Its origin (the grip, after object
/// action=fit) goes to the middle of what the bone moves: the fist.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RigHold {
    /// World direction for the tip. Default: it stays as it is turned.
    #[serde(default)]
    pub aim: Option<[f64; 3]>,
    /// Where the tip is in the object itself: x, -x, y, -y, z (default) or -z.
    #[serde(default)]
    pub axis: Option<String>,
    /// Degrees about the tip after that, counterclockwise seen from it.
    #[serde(default)]
    pub roll: f64,
    /// World metres to move the origin from the middle of the fist.
    #[serde(default)]
    pub offset: Option<[f64; 3]>,
    /// The frame of `clip` where all this is true. Default: its middle.
    /// Without clip it is the rest pose.
    #[serde(default)]
    pub frame: Option<f64>,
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
    /// Vertices with a weight over 0.5 in this vertex group: a mask, or a bone.
    // Left out when unused: an older bridge refuses fields it does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Only the connected surface around a point or a bone (one mesh only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<RigSurface>,
}

/// The surface that contains the face nearest to `point` or `bone`, one of
/// them, among the faces with vertices that match the other criteria. It goes
/// on over connected faces, only through such vertices, up to its border or a
/// limit.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RigSurface {
    /// World position, in the rest pose.
    #[serde(default)]
    pub point: Option<[f64; 3]>,
    /// The middle of this bone.
    #[serde(default)]
    pub bone: Option<String>,
    /// Stop at creases sharper than this many degrees between two faces.
    #[serde(default)]
    pub max_angle: Option<f64>,
    /// Stop where the UV map is cut.
    #[serde(default)]
    pub seams: bool,
    /// Stop where the base colour (texture) differs from that of the first
    /// face by more than this, 0-1.
    #[serde(default)]
    pub color: Option<f64>,
}

impl RigSelect {
    /// True when it uses what a bridge without the `masks` capability lacks.
    fn needs_masks(&self) -> bool {
        self.group.is_some() || self.surface.is_some()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RigArgs {
    #[serde(default)]
    pub action: RigAction,
    /// Skinned meshes, or their armature for all of its meshes: names or
    /// globs. deform and merge always cover every mesh of the armature. For
    /// bind and attach: the objects to bind or hang. For held: what hangs, or
    /// the armature for all of it.
    #[serde(default)]
    pub objects: Vec<String>,
    /// Bone names or globs.
    #[serde(default)]
    pub bones: Vec<String>,
    /// For create: the name of the new armature. For bind and attach: the
    /// armature.
    #[serde(default)]
    pub armature: Option<String>,
    /// For create and add_bones.
    #[serde(default)]
    pub new_bones: Vec<RigBone>,
    /// For mask and remove_mask: the vertex group.
    #[serde(default)]
    pub group: Option<String>,
    /// For bind: do it even if a mesh is already bound or has weights, which
    /// are lost. For mask: take the place of a group with that name.
    #[serde(default)]
    pub replace: bool,
    /// For remove: the only bones that may stay.
    #[serde(default)]
    pub keep: Vec<String>,
    /// The bone that receives: for assign and merge, the target; for remove
    /// and deform, where vertices left with no weight go (default: the
    /// nearest deforming ancestor of the bone they lost); for bind, the only
    /// bone that moves the meshes; for attach, the bone that carries.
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
    /// For stretch and held: the action to play (default: the current one).
    /// For attach: the one of hold.frame.
    #[serde(default)]
    pub clip: Option<String>,
    /// For stretch and held: frames to sample over the clip (default 24, max 250).
    #[serde(default)]
    pub samples: Option<usize>,
    /// For curl.
    #[serde(default)]
    pub curl: Option<RigCurl>,
    /// For attach.
    #[serde(default)]
    pub hold: Option<RigHold>,
    /// Report what would change, without changing it.
    #[serde(default)]
    pub dry_run: bool,
}

impl RigArgs {
    /// True when the call changes the scene.
    pub fn mutates(&self) -> bool {
        !self.dry_run
            && !matches!(
                self.action,
                RigAction::Report | RigAction::Stretch | RigAction::Held
            )
    }

    /// True for the actions of the `repair` capability.
    pub fn needs_repair(&self) -> bool {
        matches!(self.action, RigAction::Attach | RigAction::Held)
    }

    /// True when the call uses what a bridge without the `masks` capability
    /// lacks.
    pub fn needs_masks(&self) -> bool {
        let keep = self.curl.as_ref().and_then(|c| c.keep.as_ref());
        matches!(self.action, RigAction::Mask | RigAction::RemoveMask)
            || self.group.is_some()
            || self.select.iter().chain(keep).any(RigSelect::needs_masks)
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
        assert!(!args(json!({"action": "held"})).mutates());
        assert!(args(json!({"action": "attach"})).mutates());
        assert!(args(json!({"action": "merge"})).mutates());
        assert!(args(json!({"action": "curl"})).mutates());
        for action in RigAction::SKELETON {
            let a = args(json!({"action": action}));
            assert!(a.mutates() && a.action.is_skeleton());
        }
        assert!(!RigAction::Curl.is_skeleton());
        assert!(!args(json!({"action": "merge", "dry_run": true})).mutates());
    }

    #[test]
    fn what_an_older_bridge_lacks_is_told_apart() {
        for new in [
            json!({"action": "mask"}),
            json!({"action": "remove_mask"}),
            json!({"group": "Thumbs"}),
            json!({"select": {"group": "Thumbs"}}),
            json!({"select": {"surface": {"bone": "Head"}}}),
            json!({"curl": {"keep": {"surface": {"point": [0, 0, 1]}}}}),
        ] {
            assert!(args(new.clone()).needs_masks(), "{new}");
        }
        let old = args(
            json!({"action": "curl", "select": {"bones": ["A"]}, "curl": {"keep_group": "Thumb"}}),
        );
        assert!(!old.needs_masks());
        // It would refuse the names of the new fields, even empty.
        let sent = serde_json::to_value(&old).unwrap();
        for new in ["group", "surface"] {
            assert!(sent["select"].get(new).is_none(), "{sent}");
        }
    }

    /// The server checks the names of the arguments, not what is inside them.
    #[test]
    fn misspelt_nested_fields_are_refused() {
        for bad in [
            json!({"select": {"bone": ["Head"]}}),
            json!({"select": {"surface": {"bones": "Head"}}}),
            json!({"select": {"above": {"from": "Neck", "to": "Head", "untli": 1}}}),
            json!({"new_bones": [{"name": "A", "tail": [0, 0, 1], "parnet": "B"}]}),
            json!({"curl": {"keep_gruop": "Thumb"}}),
            json!({"hold": {"aims": [0, 0, 1]}}),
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
