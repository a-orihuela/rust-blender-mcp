# Arquitectura

Reglas para el revisor en `REVIEW.md`; las comprobables sin modelo, en `.claude/arquitectura.json`
(`node "C:/repository/optimus-claude/app/motor/consulta.mjs" conformidad .`). Sacadas del código el 2026-12-28.

## Módulos y dependencia permitida
- `crates/proto` → nada. Argumentos, formato de trama y archivos compartidos (`files.rs` sí toca disco: es a propósito).
- `crates/geom` → nada, ni crates externos. Lógica pura.
- `crates/bridge` → `proto`, `geom`. DLL cargada en Blender (`pyo3`).
- `crates/server` → `proto`. Servidor MCP (`rmcp`, `tokio`); habla con el puente solo por el protocolo.

## Decisiones y porqué
- `geom` aislado: se prueba sin Blender, en segundos.
- `server` sin `geom` ni `pyo3`: el ejecutable no depende de la versión de Blender ni de su Python.
- Errores: `OpErr` en `bridge` (`invalid`, `denied`), `ProtoError` en `proto`, `anyhow` en `server`. `contain_panics` convierte
  un pánico en fallo «bridge bug» y se revierte la operación, pero es la red, no la forma de avisar de un argumento malo.
- Pruebas: unitarias dentro de cada archivo; todo lo que toca Blender, en `crates/server/tests/` con un Blender propio sin interfaz.
- Archivos propios y ganchos mínimos: el original publica a menudo y las fusiones deben ser baratas.

## Trampa
- `conformidad` solo mira archivos que git conoce: uno nuevo sin `git add` no se comprueba y sale 100 %.
