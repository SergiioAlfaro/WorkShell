# Informe de la Fase 5a: explorador de archivos y SFTP

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 9 de diciembre de 2026 · Versión: 0.5.0 · Estado: **entregada; pendiente de la revisión intermedia antes de la 5b.**

## 1. Qué se ha construido

| Área | Resultado |
|------|-----------|
| Crate `sshm-transfer` | Operaciones locales (listar, crear carpeta, renombrar, borrar a la papelera de freedesktop), operaciones remotas por SFTP (las mismas, con borrado recursivo que no sigue enlaces) y motor de transferencias (ADR-35) |
| Motor | Expande carpetas sin seguir enlaces simbólicos (se informan como «no transferidos»). Cuenta los conflictos de antemano y pregunta **antes** de tocar cada elemento. Escribe a un temporal oculto y lo renombra al final, así que nunca hay un archivo a medias con el nombre final. Cancela en cualquier momento y conserva permisos (sin setuid) |
| Sesiones compartidas | Terminal, panel remoto y transferencias del mismo servidor usan una sola conexión. La que se abre para ellos se cierra sola con su último usuario (ADR-34) |
| Cola | Hasta 3 transferencias a la vez, cada una con su canal SFTP. Progreso, velocidad y tiempo restante a ~4 Hz; cancelar una o todas; reintentar solo lo fallido; detalle por archivo (hecho, omitido, no transferido con motivo, fallido, cancelado); avisos al terminar |
| Conflictos | Diálogo con tamaño y fecha de los dos lados, el servidor y la ruta. Opciones: *Sustituir*, *Omitir*, *Conservar ambos* (`nombre (1).ext`) y *Cancelar transferencia*; «aplicar a los N siguientes». Una carpeta nunca sustituye a un archivo ni al revés. La pregunta sobrevive a un bloqueo |
| Interfaz *File Transfer* | Dos paneles (local a la izquierda, remoto a la derecha) con atrás/adelante/subir/inicio, barra de ruta editable, actualizar, nueva carpeta, renombrar, eliminar y mostrar ocultos. Ordenación por nombre, tamaño o fecha (carpetas primero); selección múltiple (clic, Ctrl, Mayús, Ctrl+A); teclado (Intro, Retroceso, F2, F5, F7, Supr, flechas); arrastrar y soltar entre paneles o sobre una subcarpeta; botones *Subir* / *Descargar* |
| Panel remoto | Selector de servidor con el color y la etiqueta del grupo sensible; «conectando», «sin SFTP» (con explicación) y «conexión perdida → Reconectar» |
| Borrados | Local: a la papelera; si no hay papelera, un segundo diálogo pide borrar definitivamente. Remoto: diálogo con el nombre del servidor y la lista; en grupos sensibles hay que escribir el nombre, y el backend lo vuelve a comprobar |
| Bloqueo | Las transferencias siguen. Se cierra el panel remoto (ADR-36) y se restaura la cola al desbloquear |
| Otros | Barra de estado y Dashboard muestran las transferencias activas; historial de actividad con transferencias y borrados; textos en inglés y español |

## 2. Criterios de aceptación

| # | Criterio | Estado | Evidencia |
|---|----------|--------|-----------|
| 1 | Operaciones de RF-FT-02 en ambos paneles, borrados con confirmación mostrando el servidor | ✅ | E2E pasos 1, 2, 6 y 7 (navegar, barra de ruta, crear, abrir, renombrar con F2, eliminar con Supr, papelera); pruebas `local_panel_operations` y `browse_mkdir_rename_delete_without_following_links` (captura 04) |
| 2 | Árbol de 1 000 archivos (espacios, Unicode, caracteres especiales, 0 bytes) y archivo de 2 GiB con hashes idénticos | ✅ | `tree_of_1000_files_round_trip_and_conflicts`: 1 000 archivos con nombres como `it's "quoted".txt`, `$dollar & amp; semi*star?q.txt`, `back\slash.txt`, `tab<TAB>here.txt`, `trailing space `, `漢字テスト.md`, `emoji 🚀✨.bin` y 99 archivos vacíos; ida y vuelta con SHA-256 idénticos. `two_gib_file_and_speed_against_openssh`: 2 GiB con SHA-256 comprobado en el servidor (`sha256sum`) y tras descargar |
| 3 | Conflictos: nunca se sobrescribe sin decisión; «aplicar a todos» funciona | ✅ | Prueba Rust (se pregunta una vez con 999 restantes; omitir, sustituir, renombrar; carpeta contra archivo); prueba de aplicación vía IPC; E2E paso 4 (captura 03) |
| 4 | Cancelar no deja archivos parciales con el nombre final | ✅ | `cancelling_leaves_no_partial_file_under_the_final_name` (subida y descarga de 300 MB, cancelando a los 20 MB: ni nombre final ni temporal); E2E paso 8 |
| 5 | Enlaces simbólicos remotos no se siguen en descargas recursivas y se informan | ✅ | `remote_symlinks_are_not_followed_and_are_reported` (enlace a `/etc/passwd`, a `/etc` y a `..`); lo mismo al subir (E2E paso 3, captura 02) |
| 6 | Rendimiento ≥ 70 % del `sftp` de OpenSSH | ✅ | 2 GiB contra el mismo contenedor: subida 263 MiB/s frente a 284 (**93 %**), descarga 269 MiB/s frente a 264 (**102 %**, incluido `fsync`) |
| 7 | Revisión intermedia contigo antes de la 5b | ⏳ | Este informe |

Comprobaciones generales:

- clippy, ESLint y `tsc` estricto, sin avisos.
- 169 pruebas Rust (4 ignoradas por lentas, ejecutadas aparte) y 23 de interfaz.
- Cuatro suites E2E con todas sus comprobaciones superadas: smoke (17), conexiones (18), terminal (67) y transferencias (29).
- `cargo deny` y `npm audit` limpios.
- Paquete 0.5.0 instalado, arrancado y desinstalado en Ubuntu 24.04 limpio.

Los 57 comandos protegidos responden `VAULT_LOCKED` mientras la aplicación está bloqueada.

## 3. Errores encontrados y corregidos durante la fase

| Error | Corrección |
|-------|-----------|
| Con varios usuarios de una sesión (terminal + panel), cerrar uno podía cerrar la conexión del otro | Lista de usuarios por sesión (ADR-34); prueba `ssh_sessions_opened_for_panels_close_with_the_last_user` |
| El progreso podía pasar del 100 % si un archivo fallaba a mitad | El contador descuenta lo parcial y suma el elemento una sola vez |
| La comprobación «el panel remoto abre en la carpeta de inicio» no esperaba a la conexión | Espera explícita en el E2E |

## 4. Decisiones nuevas

- **ADR-34** Sesiones compartidas con lista de usuarios.
- **ADR-35** Motor de transferencias: temporal + renombrado, sin seguir enlaces, conflictos antes de cada elemento, canal propio por transferencia, reintento solo de lo fallido.
- **ADR-36** El panel remoto se cierra al bloquear; las transferencias y sus preguntas siguen.
- **ADR-37** No se aceptan archivos arrastrados desde otras aplicaciones en v1 (solo entre los dos paneles).
- Una transferencia es *parcialmente completada* si algún elemento falló o quedó excluido (por ejemplo, un enlace simbólico). Omitir por decisión propia cuenta como completada.
- Los nombres que no son UTF-8 se muestran (marcados) pero no se pueden operar; se informan como «no transferidos».

## 5. Limitaciones y pendientes (Fase 5b)

| Tema | Detalle |
|------|---------|
| SCP | Un servidor sin SFTP muestra la explicación; subir y descargar por SCP llega en la 5b |
| Cola | En memoria: al cerrar la aplicación se pierde. Persistencia y estado «interrumpida» en la 5b |
| Reintentos | Solo manuales («Reintentar fallidos»); los automáticos ante errores de red llegan en la 5b |
| Simultáneas | Fijas en 3; configurables en la 5b o la 7 |
| Fecha de modificación | No se conserva (como `sftp` sin `-p`); los permisos sí |
| Arrastrar desde el escritorio | No admitido en v1 (ADR-37) |
| Debian 13 | Sigue sin poder probarse aquí |

## 6. Para la revisión intermedia

Te pido que valides:

1. El comportamiento de conflictos y de «parcialmente completada».
2. Que la cola no sea persistente hasta la 5b.
3. ADR-34 a ADR-37.

Si algo del explorador no encaja con lo que esperabas (orden, columnas, atajos), es el momento de ajustarlo antes de construir SCP y la cola persistente encima.

## 7. Cómo reproducir

```
scripts/test-servers.sh up
SSHM_TEST_SSH=1 cargo test --workspace
SSHM_TEST_SSH=1 cargo test --release -p sshm-transfer --test sftp -- --ignored --nocapture   # 2 GiB y rendimiento
npx tauri build --no-bundle
xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/transfer.mjs
```

## 8. Capturas

`capturas/`:

1. Paneles.
2. Detalle con el enlace excluido.
3. Conflicto.
4. Borrado en servidor sensible.
5. Progreso.
6. Tras desbloquear.
