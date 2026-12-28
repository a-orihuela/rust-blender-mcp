---
updated: 2026-12-28
commit: f80899d
---

# rust-blender-mcp (fork)

## Propósito
Fork de `EL4CTEO/rust-blender-mcp`: servidor MCP de Blender en Rust. Aquí se añade lo que nuestros proyectos necesitan.
Reglas en `CLAUDE.md`; archivos del original modificados, en `FORK.md`.

## Mapa
- Arquitectura: ver `arquitectura.md` (crates, dependencias permitidas, errores); reglas de revisión en `REVIEW.md`.
- Añadir una herramienta: argumentos en `crates/proto/src/<x>.rs`; ganchos en `crates/proto/src/args.rs` (`Op`, `name`,
  `mutates`, `BATCH_OPS`, `BatchStep::to_op`), `crates/bridge/src/ops/mod.rs` (`undo_label`, `run_body`),
  `crates/server/src/tools.rs` (método `#[tool]`) y `crates/server/src/instructions.md`.
- `crates/bridge/src/ops/mod.rs` `transaction`: deshacer, reversión ante error y resumen de cambios ya incluidos.
- Herramienta `rig` (pesos y huesos): receta para caras deformadas y límites en `docs/rig.md`.
- `rig action=curl` (cierra manos sin huesos de dedos): `crates/bridge/src/ops/rig/curl.rs` y `crates/geom/src/curl.rs`. Mismo
  resultado que `hand_bend.py` de iso-editor (diferencia < 1e-7 en 3 personajes, con y sin inclinación).
- `rig action=create|add_bones|bind` (huesos y unión de mallas): `ops/rig/skeleton.rs` y `crates/geom/src/skeleton.rs`. Los
  pesos automáticos de Blender no fallan con error: dejan vértices sin peso si otra superficie tapa los huesos, y suman 0,98-1.
- Máscaras y superficies (`docs/rig.md`): `rig action=mask|remove_mask` y `select.group` en `ops/rig/masks.rs` (`members` y
  `exists`, compartidos con `curl.keep_group`); `select.surface` en `ops/rig/surface.rs` (lee malla, UV y color) y
  `crates/geom/src/surface.rs` (recorrido y límites). `look shading=weights`: `ops/look/weights.rs`. Capacidad `masks`.
- Clips al importar y exportar: `settle_keys` y `rate_warning` en `ops/animate/clips.rs`; la comparación de
  `verify_reimport`, en `clips` de `VERIFY` y `clip_faults` (`ops/io.rs`).
- Tableros isométricos (`docs/iso.md`): `stage ortho/ortho_scale/elevation` (`ops/stage/ortho.rs`) y `object action=fit`
  (`ops/object/fit.rs`, equivale a escalar y centrar de `prepare_prop.py`); aritmética en `crates/geom/src/iso.rs`.
- Personajes animados (`docs/character.md`): `object action=fit` con esqueleto (`ops/object/fit.rs`), clips
  (`ops/animate/clips.rs`: `clips`, `import_clips`, `rename_clips`, `rest_bones`) y `material mode=resize`
  (`ops/material/resize.rs`). Mismo resultado que `prepare_character.py`, `merge_character.py` y `prepare_prop.py` en copias
  de goblin, bran y chest (diferencia < 1e-6). `prepare_character.py` mide el fotograma actual, no el reposo que dice su
  ayuda: equivale a `options.pose=current`, y con `--lock-head` mide antes de fijar la cabeza.
- Armas (`docs/weapon.md`): `object action=fit options.length/grip/axis/flip/roll` (`ops/object/fit/held.rs`, eje largo en
  `crates/geom/src/axis.rs`). Mismo resultado que `prepare_weapon.py` de sf2remaster en copias inclinadas de 12 armas
  (diferencia < 1e-6, medida por esquinas de cara: el exportador puede fundir algún vértice distinto).
- Modelos generados (`docs/generated.md`): `measure profile=generated` (`ops/repair/generated.py`), `fill_holes` con
  `distance`/`max_edges`/`uv_from` (`ops/repair/holes.py`, `fill.py`: vértices en el mismo sitio cuentan como uno),
  `delete_faces` y `material action=paint` (`ops/repair/paint.rs`, `crates/geom/src/paint.rs`). Comparado en copias con los
  scripts de iso-editor: `cut_faces.py`, mismas caras; `fill_holes.py`, mismos agujeros y número de caras, pero sus parches
  quedaban del revés; `paint_mouth.py`, misma línea (bordes algo distintos).
- Lo que cuelga de un hueso (`docs/weapon.md`): `rig action=attach|held` (`ops/rig/hold.rs`, `hold.py`). El desplazamiento
  coincide con el nodo del GLB exportado y con colocaciones hechas a mano en Godot. Si una mano está abierta o tiene placas no
  se puede medir con fiabilidad (probado): queda como aviso para mirar. Capacidad `repair`.
- Argumento nuevo en una herramienta existente: un puente antiguo lo ignora sin avisar; añadirlo a `without_fork` y a su
  gemelo de `batch` en `crates/server/src/tools.rs`.
- Campo nuevo en `RigSelect` u otra estructura con `deny_unknown_fields`: `skip_serializing_if`, o un puente antiguo
  rechaza todas las llamadas que la usen.
- Peticiones de los proyectos: `CLAUDE.md` y `.github/ISSUE_TEMPLATE/capability-request.md`.
- `crates/server/tests/e2e.rs` comprueba el número exacto de herramientas.
- Definiciones recortadas: `crates/server/src/brief.rs`. Una herramienta nueva necesita su resumen en `SUMMARIES` (sin él
  conserva su descripción entera); el resto lo da `help`. `--definitions full` las envía completas.

## Comandos
- verify: cargo test --workspace --locked
- sensibles: ^crates/bridge/src/(guard|transport|runtime|ops/exec)\.rs$|^crates/server/src/(sessions|setup|assets|client)\.rs$|^crates/server/src/(assets/|bridge\.sha256$)|^crates/server/extension/|^npm/|^\.github/workflows/|^\.mcp\.json$
- Antes del PR, lo mismo que la CI: `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets --locked -- -D warnings`
- e2e (necesita Blender; ~1,5 min ya compilado): `cargo build --release --workspace --locked` y después
  `cargo test --release -p rust-blender-mcp --locked -- --ignored --test-threads 4`
- Iterar más rápido: `cargo build --workspace --locked` y `cargo test -p rust-blender-mcp --test rig --locked -- --ignored`
  (compilación de desarrollo, ~1 min frente a más de 2)

## Convenciones y trampas
- El MCP `blender-rust` se carga desde el `.mcp.json` del repo (ya no desde el ámbito de usuario) y `.claude/settings.json` lo aprueba, también en worktrees. Ejecuta la copia instalada en `%LOCALAPPDATA%/rust-blender-mcp/bin`, no la recién compilada. Una rama anterior no lo tiene hasta traer `main`.
- Prueba base sin cambios (`7c11615`, Windows, Blender 5.2, 2026-12-22): unitarias, clippy y 43 e2e, todo pasa.
- `cargo test` no recompila la DLL del puente: sin el `cargo build` previo, los e2e usan la anterior.
- Al reimportar un GLB con el original en la escena, sus acciones se llaman `Nod.001`; el nombre bueno está en la pista
  del NLA. Leer las pistas antes que la acción activa.
- El importador glTF guarda los tiempos en precisión simple: la última clave llega a 30,99999 y el exportador la recorta.
- `exec` protegido no deja importar `ast`: en los e2e, guardar datos entre llamadas con `json`.
- Deshacer no restaura los píxeles en memoria de una imagen que sigue existiendo: `resize` la sustituye por una copia.
- En los e2e, un `exec` sin `read_only` crea su propio paso de deshacer; al recrear el personaje, borrar también
  `D.armatures` o el nuevo se llama `Rig.001`.
- Con `use_mirror_x` en el esqueleto, colocar un hueso desde Python mueve también el del lado contrario: apagarlo al editar.
- `gh` puede apuntar al original: usar siempre `--repo a-orihuela/rust-blender-mcp`.
- Versión propia `0.6.0+fork.N` (`FORK.md`): `bridge.sha256` sigue siendo del original, así que el fork nunca descarga su puente;
  sin la DLL junto al `.exe` se detiene y lo dice.
- «session failed: … (os error 2)» al lanzar: un Blender matado deja `instances/<pid>.json` y Windows reutiliza el pid. Fallo del
  original (lo provoca su propia prueba `sweep_a_dead_instance…`), corregido en `sessions.rs` (`written_by`).
- Sin GitHub Actions en el fork: decisión del usuario (2026-12-22), por el coste. Las comprobaciones se ejecutan en local.
- No cerrar procesos `blender-mcp.exe` ni `rust-blender-mcp.exe`: son de otras sesiones.
