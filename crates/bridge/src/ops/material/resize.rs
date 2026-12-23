//! `material action=textures mode=resize`: no image over a size.

use crate::error::{OpResult, describe, invalid};
use crate::px::{Obj, Px, bpy};
use bmcp_proto::{MaterialArgs, Reply};
use pyo3::prelude::*;
use serde_json::json;

/// The size of an image with its longer side cut to `max`, in proportion.
/// None when it fits already.
fn shrink(size: [i64; 2], max: i64) -> Option<[i64; 2]> {
    let long = size[0].max(size[1]);
    (long > max).then(|| {
        size.map(|s| {
            let scaled = s as f64 * max as f64 / long as f64;
            (scaled.round() as i64).max(1)
        })
    })
}

/// Puts a copy in the place of a packed image. Undo keeps the pixels that a
/// datablock has in memory, so undoing a change of size in place would show
/// the small image over the data of the big one; a removed one is read again.
pub(crate) fn renew<'py>(py: Python<'py>, image: &Obj<'py>, name: &str) -> PyResult<Obj<'py>> {
    let new = image.call_method0("copy")?;
    new.setattr("use_fake_user", image.g("use_fake_user")?)?;
    image.call_method1("user_remap", (&new,))?;
    bpy(py)?
        .path("data.images")?
        .call_method1("remove", (image,))?;
    new.setattr("name", name)?;
    Ok(new)
}

pub(super) fn run(py: Python<'_>, a: &MaterialArgs, images: &[Obj<'_>]) -> OpResult {
    let max = a.max_size.filter(|m| *m > 0).ok_or_else(|| {
        invalid("resize needs max_size, the most pixels on the longer side, e.g. 1024")
    })?;
    let (mut lines, mut skipped) = (Vec::new(), Vec::new());
    let (mut changed, mut fit) = (Vec::new(), 0);
    for image in images {
        let name = image.string("name")?;
        let source = image.string("source")?;
        if !matches!(source.as_str(), "FILE" | "GENERATED") {
            skipped.push(format!("{name} ({})", source.to_lowercase()));
            continue;
        }
        if image.string("type")? == "MULTILAYER" {
            skipped.push(format!("{name} (multilayer)"));
            continue;
        }
        if image.opt("library")?.is_some() {
            skipped.push(format!("{name} (linked from another .blend)"));
            continue;
        }
        let size: [i64; 2] = image
            .g("size")?
            .extract::<Vec<i64>>()?
            .try_into()
            .unwrap_or_default();
        if size.contains(&0) {
            skipped.push(format!("{name} (its file is missing or not an image)"));
            continue;
        }
        let Some([w, h]) = shrink(size, i64::from(max)) else {
            fit += 1;
            continue;
        };
        // Undo cannot bring back pixels that are nowhere but in memory.
        if image.b("is_dirty")? && !a.discard_changes {
            skipped.push(format!(
                "{name} (unsaved edits, which undo could not bring back: mode=pack first, or discard_changes=true)"
            ));
            continue;
        }
        // Packed at once: saving would lose pixels that are only in memory.
        let now: Vec<i64> = image
            .call_method1("scale", (w, h))
            .and_then(|_| image.call_method0("pack"))
            .and_then(|_| renew(py, image, &name))
            .and_then(|new| new.g("size")?.extract())
            .map_err(|e| invalid(format!("cannot resize '{name}': {}", describe(py, &e))))?;
        if now != [w, h] {
            return Err(invalid(format!(
                "'{name}' came out as {now:?}, not {w}x{h}"
            )));
        }
        lines.push(format!("\n  {name}: {}x{} to {w}x{h}", size[0], size[1]));
        changed.push(json!({"image": name, "from": size, "to": [w, h]}));
    }
    let mut text = format!(
        "Resized {} image(s) to at most {max} pixels; {fit} already fitted.{}",
        changed.len(),
        lines.concat()
    );
    if !changed.is_empty() {
        text.push_str("\nThey are packed in the .blend as PNG; the files on disk are as they were, and mode=reload would bring them back. For a small GLB export with options {\"export_image_format\": \"JPEG\"}.");
    }
    if !skipped.is_empty() {
        text.push_str(&format!("\nLeft alone: {}.", skipped.join(", ")));
    }
    Ok(Reply {
        text,
        data: Some(json!({"changed": changed, "fitting": fit, "skipped": skipped})),
        blobs: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::shrink;

    #[test]
    fn the_longer_side_rules() {
        assert_eq!(shrink([2048, 2048], 1024), Some([1024, 1024]));
        assert_eq!(shrink([512, 2048], 1024), Some([256, 1024]));
        assert_eq!(shrink([4096, 1], 1024), Some([1024, 1]));
        assert_eq!(shrink([1024, 512], 1024), None);
    }
}
