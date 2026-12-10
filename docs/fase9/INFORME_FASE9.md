# Informe de la Fase 9 — Port knocking y operaciones masivas (0.10.0)

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 10 de diciembre de 2026. Plan: [`PHASE9_PLAN.md`](PHASE9_PLAN.md). Decisiones: ADR-48 y ADR-49.

**Estado:** implementación terminada y probada en el entorno de desarrollo (Ubuntu 24.04, X11 y Wayland). No se ha publicado ninguna versión ni se ha creado ningún lanzamiento.

## 1. Funcionalidades implementadas

### Port knocking por servidor

- Pestaña **Port knocking** en el formulario de conexión:
  - activar o desactivar;
  - de 1 a 16 pasos, cada uno TCP o UDP, que se pueden reordenar;
  - pausa entre llamadas, espera del puerto SSH, reintentos y pausa entre reintentos;
  - validación por campo;
  - prueba manual cancelable que no inicia sesión.
- Conexión:
  - llamadas desde este equipo a la primera dirección resuelta;
  - espera del puerto y entrega del mismo socket a SSH;
  - reintentos de la secuencia completa;
  - si falla, `PORT_KNOCK_FAILED` y ningún intento SSH;
  - paso «Port knocking» en el progreso y en la prueba de conexión.
- Servidores sin port knocking: sin ningún cambio.
- Combinación con un servidor de salto rechazada; el salto puede usar su propio port knocking.
- Privacidad:
  - la secuencia va dentro de la base cifrada;
  - no aparece en registros, historial ni progreso;
  - la exportación solo conserva `enabled`.
- Cancelación: cerrar una sesión que aún conecta corta también las llamadas (`CancellationToken` por sesión).

### Operaciones masivas

- Sección nueva en la barra lateral (Ctrl+7), con las pestañas Comandos, Enviar archivos y Descargar archivos.
- Selector de servidores: grupos completos, servidores sueltos, grupos mixtos, exclusiones, filtro y resumen. Seleccionar no ejecuta nada.
- Comandos:
  - concurrencia de 1 a 16 y límite de tiempo por servidor;
  - stdout y stderr separados (256 KiB por flujo), código de salida o señal y duración;
  - salida en vivo;
  - estados Pendiente, Conectando, En ejecución, Completado, Error y Cancelado, con resumen por estado y sin éxito global;
  - cancelar;
  - reintentar fallidos, que exige una nueva confirmación.
- Envío:
  - archivos y carpetas;
  - destino común y destino por servidor, que se crea si no existe;
  - SFTP o SCP fijo;
  - conflictos omitir, sobrescribir o renombrar;
  - progreso con porcentaje y velocidad, cancelar, reintentar y resultado final.
- Descarga: desde varios servidores a subcarpetas locales separadas, con nombres seguros y únicos.
- Seguridad:
  - diálogo con el comando exacto, o con los elementos y destinos;
  - aviso de comandos destructivos, con privilegios o con secretos;
  - número de servidores escrito, comprobado también en el backend, en los casos de riesgo (destructivo, privilegios, grupo sensible o usuario root);
  - nunca se añade `sudo`;
  - verificación de host y autenticación normales;
  - historial de actividad sin comando ni salida;
  - historial de órdenes sin secretos;
  - los comandos se cancelan al bloquear.
- Las sesiones abiertas en segundo plano (transferencias, operaciones masivas) ya no muestran avisos emergentes de conexión o fallo; su resultado aparece en su propia vista. El aviso de clave de host cambiada se mantiene.
- Interfaz completa en los 8 idiomas; axe sin infracciones en las pantallas nuevas.

### Documentación

- `docs/SSH_Manager_Documentation_ES.pdf` (38 páginas) y su fuente `docs/SSH_Manager_Documentation_ES.md`:
  - portada, índice con páginas, encabezados y pies con número de página, marcadores;
  - 37 apartados, de Portada a Glosario;
  - 3 diagramas y 14 capturas reales del E2E.
- Generador: `scripts/docs/build_pdf.py`.
- Actualizados: TECHNICAL_DECISIONS (ADR-48 y ADR-49), REQUIREMENTS (RF-KNOCK y RF-BULK), DEVELOPMENT_ROADMAP, TESTING_STRATEGY, ARCHITECTURE, DATABASE_DESIGN (v6), SECURITY, UI_UX_DESIGN, las guías de usuario en inglés y español, y README.

## 2. Archivos creados y modificados

**Creados:**

- Backend:
  - `crates/sshm-ssh/src/knock.rs`
  - `src-tauri/src/services/bulk.rs`
  - `src-tauri/src/tests_phase9.rs`
- Interfaz:
  - `src/features/bulk/{BulkPage,TargetSelector,RunsList,BulkEvents}.tsx`
  - `src/features/bulk/{bulk,bulkStore}.ts` y `bulk.test.ts`
  - `src/features/connections/KnockingTab.tsx`
  - `src/shared/bulk/command-rules.json`
  - `src/i18n/locales/*/bulk.json` (8 idiomas)
- Pruebas: `e2e/phase9.mjs`
- Servidor de pruebas:
  - `test/ssh-servers/knockd.conf`
  - servicio `knock` en `compose.yaml`, `Dockerfile` y `entrypoint.sh`
- Documentación:
  - `scripts/docs/build_pdf.py`
  - `docs/SSH_Manager_Documentation_ES.{md,pdf}`
  - `docs/images/*.svg|png`
  - `docs/images/screens/*.png`
  - `docs/fase9/{PHASE9_PLAN,INFORME_FASE9}.md`
- Permisos: 10 archivos `permissions/autogenerated/*` nuevos.

**Modificados:**

- `sshm-core`: `model.rs`, `error.rs`, `activity.rs`.
- `sshm-ssh`: `client.rs`, `lib.rs`, `Cargo.toml`.
- `sshm-storage`: `migrations.rs` (v6), `repo.rs`, `database.rs`.
- `sshm-transfer`: `error.rs`.
- Servicios `sessions`, `transfers`, `prompts`, `data` y `connections`.
- `model.rs`, `commands.rs`, `lib.rs`, `state.rs`, `command_list.rs`, `capabilities/default.json`.
- Interfaz:
  - `ConnectionForm.tsx`, `ConnectionsPage.tsx`, `dialogs.tsx`;
  - `TransferEvents.tsx`, `SessionEvents.tsx`;
  - `AppShell.tsx`, `navigation.ts`, `App.tsx`, `HelpPage.tsx`;
  - `client.ts` y bindings;
  - traducciones (nav, connections, errors, activity, history) y `same-as-english.json`.
- Versión 0.10.0 en `Cargo.toml`, `package.json` y `tauri.conf.json`; entrada nueva en el registro de cambios.

No se ha añadido ninguna dependencia nueva. `tokio-util` ya estaba en el espacio de trabajo y ahora también lo usan `sshm-ssh` y `src-tauri`.

## 3. Pruebas y resultados

Todas se han ejecutado realmente. Las llamadas de port knocking solo se enviaron a `127.0.0.1` y al contenedor local `knock`, a través del puente Docker; nunca a servidores externos.

| Conjunto | Resultado |
|---|---|
| `cargo test --workspace` con los servidores reales (`SSHM_TEST_SSH=1`, en serie) | 294 superadas, 0 fallidas (4 ignoradas, ya existentes) |
| Fase 9 en Rust (`tests_phase9`, 11 pruebas) | 11/11 |
| Unitarias nuevas (`knock.rs` 6, `bulk.rs` 5, modelo) | Superadas |
| vitest | 46/46 (9 nuevas) |
| tsc, eslint, clippy (`-W clippy::all`), cargo fmt | Sin errores ni avisos |
| E2E X11, batería completa | 327 comprobaciones superadas (phase9: 31) |
| E2E Wayland, batería completa | 311 comprobaciones superadas (phase9: 31) |
| cargo deny / cargo audit / npm audit | Correctos / 0 vulnerabilidades (4 avisos permitidos, ya conocidos) / 0 |
| Paquete `.deb` 0.10.0 con lintian | Sin errores ni avisos (solo se suprime el correo provisional) |
| Instalación en un contenedor limpio de Ubuntu 24.04 | Correcta |
| Actualización 0.9.1→0.10.0 y 0.3.0→0.10.0, desinstalación y purga | Los datos del usuario se conservan |

**Correspondencia con las pruebas exigidas:**

- Configuración: `knock_configuration_is_validated_saved_and_kept_out_of_exports`.
- Secuencias TCP/UDP, reintentos y tiempos de espera: `knock.rs`, `knock_test_reports_open_closed_and_cancelled` y `ssh_wrong_sequence_fails_with_retries_and_no_ssh_attempt`.
- Integración con SSH: `ssh_knocking_opens_the_port_and_the_session_connects`.
- Servidores sin knocking: `servers_without_knocking_connect_exactly_as_before` y la regresión.
- Comandos y errores individuales: `ssh_bulk_command_reports_each_server_independently`.
- Concurrencia, cancelación, límite de tiempo y salida grande: `ssh_bulk_concurrency_cancel_timeout_and_large_output`, que también comprueba que los procesos remotos terminan al cancelar.
- SCP y SFTP masivos, destino por servidor, destino nuevo, conflictos, SFTP forzado sin SFTP, descargas a carpetas separadas y reintento: `ssh_bulk_upload_download_conflicts_and_retry`.
- Seguridad del historial y credenciales: `bulk_command_errors_are_per_server_and_secrets_stay_out_of_history`, `bulk_commands_are_validated_and_risky_ones_need_the_typed_count`, `bulk_cancel_while_connecting_leaves_no_session`, `e2e/security.mjs` y `e2e/phase9.mjs` (registros y carpeta de datos).

## 4. Problemas encontrados y soluciones

- **Proxy de Docker en el servidor de pruebas.** El proxy de Docker acepta cualquier conexión a un puerto publicado, lo que habría ocultado el cortafuegos de `knockd`. Se usa la dirección del puente local.
- **Datagrama UDP vacío.** Bash no envía un datagrama UDP vacío; se comprobó que `knockd` acepta el que envía la aplicación.
- **Pruebas en paralelo.** Dos pruebas contra el mismo `knockd`, o la prueba de clave cambiada de la Fase 3, interfieren entre sí. La batería con servidores se ejecuta en serie, como hasta ahora.
- **Carpeta de destino inexistente.** El primer E2E falló porque la carpeta de destino del envío no existía. Ahora el envío masivo la crea (`mkdir -p`) y hay una prueba para ello.
- **Avisos emergentes de más.** En las operaciones masivas aparecía un aviso «Conectado a…» por cada servidor. Las sesiones en segundo plano ya no los muestran.
- **Docker detenido.** El demonio de Docker del entorno se detuvo una vez y se reinició (contenedores y pruebas repetidos).

## 5. Limitaciones

- Port knocking:
  - solo se llama a la primera dirección resuelta;
  - no se combina con un servidor de salto en la misma conexión;
  - no admite fwknop ni paquetes firmados;
  - solo se ha probado con `knockd`.
- Cancelar un comando envía SIGTERM y cierra el canal; que el proceso remoto termine depende del servidor (comprobado con OpenSSH 9.x).
- Los comandos no tienen terminal: los interactivos, o `sudo` con contraseña, no funcionan.
- La salida se limita a 256 KiB por flujo y servidor.
- Los resultados de las operaciones masivas solo viven en memoria.
- En la descarga, las rutas remotas se escriben a mano y son las mismas para todos los servidores.
- El detector de comandos destructivos es una lista de patrones; avisa, no bloquea.
- Validación pendiente en Debian 13, Ubuntu 26.04 y escritorios reales (GNOME, KDE, Xfce).
- Para la 1.0.0 siguen pendientes el correo del mantenedor y la URL del repositorio.

## 6. Ubicación de la documentación

- PDF: `docs/SSH_Manager_Documentation_ES.pdf`
- Markdown: `docs/SSH_Manager_Documentation_ES.md`

El PDF se ha regenerado y verificado (apertura, número de páginas, los 37 títulos e imágenes).
