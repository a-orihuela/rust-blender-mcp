# Revisión de rust-blender-mcp (fork)

## Qué es un fallo aquí
- Una operación que falla y deja la escena a medias, o que cambia algo sin su paso de deshacer.
- Un puente antiguo que ignora en silencio un argumento nuevo, o que rechaza llamadas que antes aceptaba.
- Un script de `exec` protegido que consigue tocar disco, red o procesos; o un token que acaba en un log o en una respuesta.
- La descripción de una herramienta, `help` o `docs/` dicen algo que el código no hace.

## Siempre revisar
- `crates/bridge/src/guard.rs`, `ops/exec.rs`, `transport.rs`: política de `exec`, solo lectura y autenticación por token.
- `crates/server/src/sessions.rs`, `setup.rs`, `assets.rs`, `assets/`: descargas (https y SHA-256), descompresión e instalación.
- `Op::mutates` (`crates/proto/src/args.rs`): una acción que escribe y no se declara se salta el modo solo lectura y el deshacer.
- Argumento nuevo en una herramienta existente: está en `without_fork` y en su gemelo de `batch` (`crates/server/src/tools.rs`).

## Arquitectura
- `crates/proto` y `crates/geom` no dependen de otro crate del workspace; `bridge` solo de los dos; `server` solo de `proto`.
- `geom` no usa crates externos ni toca disco, red o procesos.
- `pyo3` solo en `bridge`; `rmcp`, `tokio` y `anyhow` solo en `server`.
- La lógica pura (geometría, píxeles, pesos) va en `geom` con prueba unitaria; `bridge` solo lee y escribe en Blender.
- En `bridge`, un error esperado se devuelve con `invalid()` o `denied()`; `unwrap`/`expect` solo para invariantes internas.
- `println!` solo en los subcomandos de `main.rs` y `setup.rs`: mientras se atiende MCP, stdout es el canal del protocolo.
- Lo nuevo del fork va en archivos propios, sin reformatear ni renombrar código del original; el archivo del original que se toca figura en `FORK.md`.
- Una capacidad nueva trae su prueba de extremo a extremo en `crates/server/tests/` y su línea en `docs/`.

## No revisar
- `Cargo.lock`, imágenes de `docs/`, y el estilo del código que viene del original.

## Formato
- Evidencia como `ruta:línea` en cada hallazgo.
- Etiqueta: Importante, Nit o Preexistente. Máximo 3 nits.
- Resumen que empieza con el número de hallazgos; si no hay nada que arreglar, dilo claramente.

## Hallazgos recurrentes
- (ninguno todavía)
