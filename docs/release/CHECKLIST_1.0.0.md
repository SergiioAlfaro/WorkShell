# Lista de comprobación para publicar WorkShell 1.0.0

La 1.0.0 **no se publica** hasta que todos los puntos obligatorios estén marcados. Nada de esta lista crea etiquetas, *releases* ni publicaciones por sí mismo: cada paso de publicación necesita autorización expresa del mantenedor.

## A. Datos pendientes (obligatorios)

- [ ] **Correo del mantenedor.** Sustituir `pending@invalid` en:
  - `src-tauri/Cargo.toml` → `authors = ["Sergio Alfaro Lorite <correo>"]` (campo `Maintainer` del `.deb` y registro de cambios);
  - `src-tauri/tauri.conf.json` → `bundle.publisher`.
- [ ] **URL del repositorio** confirmada. Añadirla en:
  - `Cargo.toml` → `[workspace.package] repository = "<url>"`. `package-extras.mjs` la toma de ahí para el `copyright` (`Source:`) y para AppStream (`<url type="homepage">`);
  - `package.json` → `"repository": "<url>"`.
- [ ] Quitar `bogus-mail-host,bogus-mail-host-in-debian-changelog` de `--suppress-tags` en `scripts/build-deb.sh`. Con los datos reales, lintian debe quedar sin errores sin suprimir nada.
- [ ] `appstreamcli validate --pedantic src-tauri/packaging/gen/com.sergioalfaro.workshell.metainfo.xml` sin avisos.

## B. Validación humana (obligatoria)

- [ ] `docs/VALIDACION_EXTERNA.md`: combinaciones **V1, V2, V4 y V5 aceptadas** (Debian 13 GNOME Wayland, Debian 13 Plasma Wayland, Debian 13 Xfce X11, Ubuntu 26.04 GNOME Wayland). Hojas de resultados archivadas en `docs/release/validacion/`.
- [ ] Actualización, desinstalación y purga (guía §6) correctas en Debian 13 y en Ubuntu 26.04.
- [ ] Prueba de usabilidad con 2 principiantes (`docs/fase7/PRUEBA_USABILIDAD.md`): al menos 10 de 12 tareas sin ayuda por persona, y la huella del servidor comprobada antes de aceptar.
- [ ] Revisión nativa de las traducciones, al menos español y las que se anuncien como completas. Si alguna no se revisa, decir en las notas que está pendiente de revisión nativa.
- [ ] Decisión sobre la licencia de los metadatos AppStream (propuesta: CC0-1.0).

## C. Construcción de la versión

- [ ] Versión `1.0.0` en `Cargo.toml`, `package.json` y `src-tauri/tauri.conf.json`; `cargo update -w` y `npm install --package-lock-only`.
- [ ] Entrada `1.0.0` al principio de `src-tauri/packaging/changelog.json`, con la fecha real.
- [ ] Notas de la versión revisadas: `docs/release/RELEASE_NOTES_1.0.0.en.md` y `.es.md`. Quitar la marca de borrador.
- [ ] **Construir en CI (Debian 12)**, no en una máquina de desarrollo. El `.deb` hereda la versión de glibc del sistema donde se compila: los candidatos de desarrollo, compilados en Ubuntu 24.04, piden `libc6 (>= 2.39)` y no se instalan en Debian 12. El de CI pide `>= 2.36`.
- [ ] CI completa en verde: Rust, interfaz, *fuzzing* corto, auditorías, E2E en X11 y Wayland, sondas de seguridad, paquete con lintian e instalación en Debian 12, Debian 13, Ubuntu 24.04 y Ubuntu 26.04.
- [ ] `cargo audit`, `cargo deny check` y `npm audit --audit-level=high` sin vulnerabilidades el mismo día.
- [ ] `sha256sum workshell_1.0.0_amd64.deb > SHA256SUMS`. Opcional: firma GPG del mantenedor (`gpg --armor --detach-sign SHA256SUMS`).
- [ ] Instalar ese mismo `.deb` (el de CI) en una máquina limpia y repetir P1–P10 de la guía de validación.

## D. Publicación (solo con autorización expresa)

- [ ] Etiqueta `v1.0.0` sobre el *commit* construido.
- [ ] *Release* con el `.deb`, `SHA256SUMS` (y su firma) y las notas.
- [ ] Anunciar la URL de descarga solo después de comprobar que la suma publicada coincide con el archivo.
