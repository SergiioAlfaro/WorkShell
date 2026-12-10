# Revisión de seguridad — SSH Manager 0.9.0 (Fase 8)

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 10-12-2026. Método: repaso punto por punto de `docs/fase1/SECURITY.md`. Cada punto se comprueba en el código, en las pruebas existentes y, cuando es posible, en ejecución contra la aplicación publicada (binario de release, usuario sin privilegios, *sandbox* de WebKit activo).

**Resultado:** no hay hallazgos de gravedad alta. Hay dos de gravedad media, ya corregidos y con pruebas. De los tres de gravedad baja, uno está corregido; la propuesta para los otros dos es aceptarlos y documentarlos. Queda una decisión pendiente (S-03).

## 1. Hallazgos

| ID | Hallazgo | Gravedad | Estado |
|---|---|---|---|
| S-01 | Las notificaciones del escritorio de transferencias incluían los **nombres de archivo**, en contra de SECURITY §9 y ADR-44. Una notificación puede quedar en el historial del escritorio o en la pantalla de bloqueo. | Media | **Corregido.** Solo muestra el nombre del servidor. Prueba `TransferEvents.test.tsx` (falla con el código anterior). |
| S-02 | No existía la confirmación tras **3 fallos de autenticación en 5 minutos** (SECURITY §4). Un usuario o un reintento podía provocar un bloqueo de fail2ban en el servidor. | Media | **Implementado.** El backend responde `AUTH_RETRY_CONFIRM` y la interfaz pregunta antes de reintentar. Los reintentos automáticos de transferencias nunca confirman por su cuenta. Pruebas `tests_phase8` (unidad y contra OpenSSH real). Textos en los 8 idiomas. |
| S-03 | La **rotación de la DEK** (SECURITY §3.4: «acción avanzada en Ajustes») no está implementada. | Baja | **Pendiente de decisión.** Propuesta: dejarla para la v1.x. Requiere re-cifrar la base con SQLCipher y reescribir `vault.json` de forma atómica; un fallo a medias perdería los datos, así que no conviene improvisarla al final. SECURITY.md ya lo refleja. |
| S-04 | El reenvío de agente no existe (SSH Manager nunca lo hace, más estricto que lo diseñado), pero al importar `ForwardAgent yes` se ignoraba **sin avisar**. | Baja | **Corregido.** La importación avisa. Prueba en `config_import`. |
| S-05 | Dos variables de prueba siguen activas en el binario publicado: `SSHM_E2E_EXPORT_DIR` (exportar sin diálogo) y `SSHM_ALLOW_ROOT_FOR_DEVELOPMENT`. | Baja | **Propuesta: aceptado y documentado** (SECURITY §13). Solo las puede fijar quien ya controla el entorno del usuario (A6/A7, fuera de alcance). Los archivos siguen siendo 0600 y la copia, cifrada. |

Avisos de dependencias (`cargo audit`): `chrono`, `zbus_names`, `zvariant` y `zvariant_derive` están sin mantenimiento. No tienen vulnerabilidad conocida y llegan a través de Tauri y del plugin de notificaciones. Se aceptan y se vigilan. La vulnerabilidad RUSTSEC-2026-0662 (`p521`) se corrigió en la Fase 7.

## 2. Comprobaciones por apartado

| SECURITY | Comprobación | Evidencia | ✓ |
|---|---|---|---|
| §3.1 Esquema de claves | Argon2id v0x13 → HKDF-SHA256 con etiquetas separadas (`kek`, `verify`, `db`). XChaCha20-Poly1305 con AAD en la DEK envuelta y en cada secreto. Comparación en tiempo constante (`subtle`). | `crates/sshm-vault/src/crypto.rs`; vector de prueba de RFC 9106; pruebas de manipulación de AAD (Fase 2) | ✅ |
| §3.2 Parámetros | 128 MiB, iteraciones calibradas a ≈1 s, sal de 16 B por instalación y por cambio | `vault.rs`, ADR-25; desbloqueo medido: 1,0 s | ✅ |
| §3.4 Cambio de contraseña | Misma DEK re-envuelta, escritura atómica | Pruebas de la Fase 2 | ✅ (rotación de DEK: S-03) |
| §3.5 Sin recuperación | Restablecer exige `RESET`, borra vault, base, `-wal`/`-shm` y copias previas; no toca `~/.ssh` | Pruebas de la Fase 2 | ✅ |
| §3.6 Alcance del cifrado | Base completa con SQLCipher; secretos cifrados también campo a campo | Ejecución: tras toda la batería E2E, `grep` de la contraseña de prueba en los datos, registros y caché de cada ejecución → **0 coincidencias** | ✅ |
| §4 Intentos repetidos | Retardos crecientes con contador persistente; confirmación tras 3 fallos SSH | Pruebas de la Fase 2; S-02 | ✅ |
| §5 Memoria | DEK en página con `mlock` y `zeroize`; `secrecy` para contraseñas; `PR_SET_DUMPABLE=0`; `umask 077` | `locked.rs`, `hardening.rs`. Ejecución: otro proceso del mismo usuario **no puede leer** `/proc/<pid>/smaps` de la aplicación (comprobado al medir memoria); datos y registros 0600 y carpetas 0700 (prueba de instalación y prueba de actualización) | ✅ |
| §5 Secretos fuera de la interfaz | Solo `hasPassword` y `hasPassphrase` | `e2e/security.mjs`: ninguna respuesta contiene la contraseña ni la frase de paso guardadas | ✅ |
| §6 Claves de host | `known_hosts` del sistema y del usuario (también con nombres cifrados); propio por defecto; cada salto verificado; cambio → aborta sin «conectar igualmente»; `@revoked` rechazado; ningún ajuste para desactivarlo | Pruebas de las Fases 3 y 4 contra OpenSSH; E2E de conexiones (Rechazar tiene el foco) | ✅ |
| §7 Autenticación | Agente preferido; clave leída solo al conectar; algoritmos antiguos solo con opción por conexión y aviso | Pruebas de la Fase 3; S-04 | ✅ |
| §8 Contenido remoto | SCP: nombres validados y *fuzzing* (1 h por objetivo). SFTP sin seguir enlaces. Monitor con *nonce* y *fuzzing*. Terminal sin OSC 52, enlaces solo http/https con confirmación, título del servidor ignorado (no hay manejador de título), pegado con confirmación. Créditos y búfer de 2 MiB. | Fases 4, 5b y 6; `e2e/security.mjs`: `open_external_url("file:///etc/passwd")` → `INVALID_INPUT` | ✅ |
| §9 Superficie de escritorio | CSP estricta; capacidades mínimas; sin plugins `fs` ni `shell` | `e2e/security.mjs` desde la WebView real: `fs`, `shell`, `opener` (rutas y URLs), lectura del portapapeles por el plugin, `dialog\|save` y comandos inexistentes → **rechazados por la ACL**; `fetch` a Internet e imágenes remotas → bloqueados; `<script>` en línea → no se ejecuta | ✅ |
| §9 Bloqueo | Con la aplicación bloqueada, los comandos de datos responden `VAULT_LOCKED` | `e2e/security.mjs` (7 comandos, entre ellos portapapeles, archivos locales, copia y abrir sesión). Revisión de los 78 comandos: todos llaman a `require_unlocked`, salvo los del vault, las preferencias, `app_info` y `user_activity` | ✅ |
| §9 Archivos | Descargas con permisos `& 0o777` (sin setuid, setgid ni sticky); borrado local a la papelera; raíz y carpeta personal protegidas | `sshm-transfer/src/engine.rs`; pruebas de la Fase 5 | ✅ |
| §9 Notificaciones | Desactivables, solo sin foco, sin nombres de archivo | S-01; con la aplicación bloqueada los ajustes se vacían y no se envía ninguna notificación | ✅ |
| §9 Root | Se niega a arrancar | Prueba de instalación («Root is refused») | ✅ |
| §10 Registros y exportaciones | Sin secretos ni contenido de terminal; exportaciones 0600; copia cifrada | Prueba de marcadores secretos (Fases 2–7); `tests_phase7`; `e2e/phase7.mjs`; búsqueda tras la batería (§3.6) | ✅ |
| §11 Cadena de suministro | Archivos de bloqueo versionados; `cargo audit`, `cargo deny` y `npm audit` en CI | Ejecución: sin vulnerabilidades; 4 avisos de crates sin mantenimiento aceptados | ✅ |
| §12 Paquete | Sin scripts de mantenedor y sin servicios; desinstalar y purgar no tocan los datos del usuario | `dpkg-deb --ctrl-tarfile`: solo `control` y `md5sums`. `scripts/upgrade-test.sh`: actualizar desde 0.3.0, 0.7.0 y 0.8.0, desinstalar, reinstalar y purgar conservan los datos, y la contraseña guardada sigue funcionando | ✅ |

## 3. Pruebas nuevas de esta revisión

- `e2e/security.mjs`: 21 sondas desde la WebView (capacidades, CSP, secretos y bloqueo). Añadida a CI.
- `src-tauri/src/tests_phase8.rs`: contador de fallos de autenticación y cuarto intento contra OpenSSH real.
- `src/features/transfer/TransferEvents.test.tsx`: las notificaciones no llevan nombres de archivo.
- Prueba de `ForwardAgent` en la importación de `~/.ssh/config`.
- `scripts/upgrade-test.sh` + `e2e/upgrade.mjs`: los datos sobreviven a actualizar, desinstalar y purgar, y los permisos son 0600.
