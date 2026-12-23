//! Repairs of generated models (Meshy, for one), and the check that proposes
//! them. The Python that walks meshes is in `repair/`; what does not need
//! Blender is in bmcp_geom::paint.

use crate::error::{OpErr, invalid};
use crate::px::{Obj, Px};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyDict};
use std::ffi::CString;

pub mod generated;
pub mod paint;

pub(crate) const HOLES: &str = include_str!("repair/holes.py");
pub(crate) const NAMES: &str = include_str!("repair/names.py");
pub(crate) const FILL: &str = include_str!("repair/fill.py");

/// Runs a source of ours in `scope`.
pub(crate) fn run_source(
    py: Python<'_>,
    source: &str,
    scope: &Bound<'_, PyDict>,
) -> Result<(), OpErr> {
    let code = CString::new(source).map_err(|_| invalid("a helper script has a NUL"))?;
    Ok(py.run(&code, Some(scope), None)?)
}

/// Where the base colour of a material comes from: (image, UV map or None),
/// (r, g, b), or a text saying why it cannot be read.
pub(crate) const BASE_COLOR: &std::ffi::CStr = cr#"
from mathutils import Color

def source(mat):
    if mat is None:
        return (0.8, 0.8, 0.8)
    if mat.node_tree is None:
        return tuple(Color(mat.diffuse_color[:3]).from_scene_linear_to_srgb())
    p = next((n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
    if p is None:
        return "has no Principled BSDF"
    start = p.inputs["Base Color"]
    if not start.is_linked:
        return tuple(Color(start.default_value[:3]).from_scene_linear_to_srgb())
    queue, seen = [l.from_node for l in start.links], set()
    while queue:
        n = queue.pop(0)
        if n in seen:
            continue
        seen.add(n)
        if n.type == "TEX_IMAGE":
            if n.image is None:
                return "has an image node without image"
            if n.image.source == "TILED":
                return "uses a UDIM image"
            at = n.inputs["Vector"]
            if not at.is_linked:
                return (n.image, None)
            by = at.links[0].from_node
            if by.type == "UVMAP":
                return (n.image, by.uv_map or None)
            return "does not place its image by a plain UV map"
        queue += [l.from_node for i in n.inputs for l in i.links]
    return "gets its colour from nodes without an image"
"#;

/// The pixels of an image, to be read by UV.
pub(crate) struct Picture {
    pub size: [usize; 2],
    pub channels: usize,
    pub pixels: Vec<f32>,
}

impl Picture {
    pub(crate) fn read(image: &Obj<'_>) -> Result<Self, OpErr> {
        let py = image.py();
        let size = image.g("size")?;
        let size: [usize; 2] = [size.get_item(0)?.extract()?, size.get_item(1)?.extract()?];
        let channels: usize = image.g("channels")?.extract()?;
        let n = size[0] * size[1] * channels;
        if n == 0 {
            return Err(invalid(format!(
                "the image '{}' has no pixels: its file is missing",
                image.string("name")?
            )));
        }
        let bytes = PyByteArray::new_with(py, n * 4, |_| Ok(()))?;
        let view = py
            .import("builtins")?
            .getattr("memoryview")?
            .call1((&bytes,))?
            .call_method1("cast", ("f",))?;
        let read = image.g("pixels")?.call_method1("foreach_get", (&view,));
        view.call_method0("release")?;
        read?;
        Ok(Self {
            size,
            channels,
            pixels: bytes
                .to_vec()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_ne_bytes(*b))
                .collect(),
        })
    }

    pub(crate) fn at(&self, uv: [f32; 2]) -> [f32; 3] {
        let [x, y] = std::array::from_fn(|k| {
            let size = self.size[k];
            ((uv[k].rem_euclid(1.0) * size as f32) as usize).min(size - 1)
        });
        let first = (y * self.size[0] + x) * self.channels;
        std::array::from_fn(|k| self.pixels[first + if self.channels < 3 { 0 } else { k }])
    }
}
