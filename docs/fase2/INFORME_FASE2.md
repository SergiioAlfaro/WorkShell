# Informe de la Fase 2 — Fundación de la aplicación

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 9 de diciembre de 2026 · Versión: 0.2.0 · Estado: **entregada, pendiente de tu validación** (en particular en Debian 13).

## 1. Qué se ha construido

| Área | Resultado |
|------|-----------|
| Workspace | `sshm-core`, `sshm-vault`, `sshm-storage` y la app Tauri `src-tauri`. Los crates SSH, de transferencias y de monitor se crearán en sus fases (no se dejan crates vacíos) |
| Vault | Argon2id calibrado (128 MiB, 3–12 pasadas, ≈1 s), HKDF, XChaCha20-Poly1305, DEK envuelta, verificador separado, política de contraseñas, retardo persistente tras fallos, cambio de contraseña sin re-cifrar, restablecimiento |
| Almacenamiento | SQLCipher 4.20 (base de datos completa cifrada, Q-01), migración v1, hilo propietario, copias antes de migrar, integridad por HMAC de página |
| Seguridad del proceso | `umask 077`, sin volcados de memoria ni ptrace (`PR_SET_DUMPABLE`), rechazo de root, claves en memoria bloqueada con borrado al liberarse, base de datos cerrada al bloquear |
| IPC | 14 comandos (9 públicos, 5 protegidos), lista única, un permiso por comando, capacidad mínima, sin plugins; CSP estricta; tipos TypeScript generados desde Rust |
| Bloqueo | Manual (botón y Ctrl+L), automático por inactividad (temporizador en el backend), eventos registrados aunque esté bloqueada |
| Interfaz | Bienvenida en 3 pasos, desbloqueo con cuenta atrás, shell con barra lateral plegable y barra de estado, Dashboard esqueleto con datos reales (actividad, errores), Ajustes (idioma, tema, bloqueo, retención, sesiones al bloquear, cambio de contraseña, restablecer), páginas «Próximamente» para los módulos futuros |
| i18n | Inglés y español completos (7 espacios de nombres); los otros 6 idiomas aparecen en orden como «próximamente»; ca/gl/eu usan español mientras tanto |
| Temas | Claro, oscuro y sistema, con los tokens de `UI_UX_DESIGN.md` |
| Logs | Rotación diaria, 7 archivos, 0600, sin secretos |
| Paquete | `ssh-manager_0.2.0_amd64.deb` (5,6 MiB), `.desktop` con categorías propias, iconos 32–512 px |
| Pruebas | 41 pruebas Rust (más 16 que generan los tipos TypeScript), 10 de frontend, prueba E2E de 17 comprobaciones, prueba de instalación, servidores OpenSSH de prueba |
| CI | `.github/workflows/ci.yml` (lint, pruebas, auditoría, `.deb` en Debian 12, instalación en Debian 13 / Ubuntu 24.04 / 26.04, E2E). **No ejecutado**: falta el repositorio (Q-07) |

## 2. Criterios de aceptación

| # | Criterio | Estado | Evidencia |
|---|----------|--------|-----------|
| 1 | El primer inicio crea el vault; la BD no contiene la contraseña ni la DEK en claro | ✅ | `vault::file_does_not_contain_password_or_keys`, `database::creates_encrypted_database` (cabecera y esquema ilegibles), `secrets_never_reach_disk_or_logs` |
| 2 | Contraseña incorrecta → mensaje genérico; desde el 4.º fallo, retardo creciente que persiste tras reiniciar | ✅ | `vault::throttling_persists` (2 s, 4 s, 8 s… 60 s), E2E paso 4, cuenta atrás en la pantalla |
| 3 | Desbloqueo entre 0,5 y 1,5 s en el hardware de referencia | ⚠️ Parcial | 0,51 s medido en el equipo de desarrollo (Xeon 2,3 GHz). Falta medir en el hardware de referencia (Q-08) |
| 4 | Tras cambiar la contraseña, un secreto previo se descifra y la antigua deja de funcionar | ✅ | `vault::change_password_keeps_secrets`, `tests::full_lifecycle` |
| 5 | Manipular un byte de un secreto o de la DEK envuelta da error de integridad | ✅ | `tampered_wrapped_key_is_integrity_error`, `tampered_nonce_…`, `secret_roundtrip_and_binding`, `database::tampering_is_detected` |
| 6 | Bloqueo automático; bloqueada, todo comando protegido devuelve `VAULT_LOCKED` | ✅ | `locks_after_configured_inactivity`; `protected_commands_via_ipc_fail_while_locked` recorre los 5 comandos protegidos por el IPC real con su ACL; `every_command_is_classified_once` |
| 7 | Cambio de idioma en/es y de tema sin reiniciar | ✅ | E2E paso 3, capturas 05 y 07 |
| 8 | Vectores oficiales de Argon2id y XChaCha20-Poly1305 | ✅ | RFC 9106 §5.3 y draft-irtf-cfrg-xchacha §A.3.1 |
| 9 | El `.deb` se instala en Debian 13 y Ubuntu 24.04 y arranca | ⚠️ Parcial | Ubuntu 24.04 limpio: ✅ (`scripts/install-test.sh`). **Debian 13: no probado** (ver §4) |
| 10 | Los logs de toda la batería de pruebas no contienen secretos marcados | ✅ | `secrets_never_reach_disk_or_logs` (logs a nivel TRACE y todos los archivos generados) |

Reglas comunes: clippy sin avisos ✅ · `tsc` estricto ✅ · ESLint (incluida la regla que prohíbe textos literales) ✅ · `cargo fmt` ✅ · `cargo audit`: 0 vulnerabilidades, 1 aviso de crate sin mantenimiento (`chrono`, dependencia indirecta de Tauri) ✅ · `cargo deny` ✅ · `npm audit`: 0 vulnerabilidades ✅ · documentación actualizada (ADR-25 a ADR-28) ✅.

Pruebas adicionales no pedidas: una página cargada desde un origen externo no puede invocar ningún comando (`remote_origin_is_rejected_by_acl`); todos los archivos creados son 0600 (`created_files_are_private` y prueba de instalación); el reinicio conserva vault, idioma y tema (E2E paso 5).

## 3. Desviaciones respecto a lo planificado

| Tema | Plan | Realidad | Motivo |
|------|------|----------|--------|
| Argon2id | 64 MiB × 3 fijo | Calibrado: 128 MiB × 3–12 | 64 MiB × 3 tardaba 0,1 s, lejos del objetivo (ADR-25) |
| Vault y prefs | Tablas en SQLite | `vault.json` y `prefs.json` | Consecuencia de SQLCipher (ADR-26) |
| Rust mínimo | — | 1.94 | Tauri 2.13 lo exige (ADR-27) |
| Compilación del `.deb` | En Debian 12 | En Ubuntu 24.04 (glibc 2.39) | Sin acceso a imágenes Debian aquí. Funciona en Ubuntu 24.04+ y Debian 13; la CI compilará en Debian 12 |
| `Suggests: openssh-client` | En el paquete | Omitido | El empaquetador de Tauri no admite ese campo |
| Contraseña visible | — | Los campos nunca muestran la contraseña | SECURITY «no mostrar contraseñas en pantalla» |
| E2E | WebdriverIO | Script sin dependencias sobre W3C WebDriver | Evita una docena de paquetes npm para lo mismo |

## 4. Lo que no se ha podido verificar aquí y necesito que pruebes

El entorno de desarrollo bloquea los repositorios de Debian y Docker Hub, por lo que:

1. **Instalación y arranque en Debian 13.** Como root en una VM o contenedor Debian 13 limpio:
   `sh scripts/install-test.sh ./ssh-manager_0.2.0_amd64.deb`
   y después, con tu usuario y escritorio reales, abrir SSH Manager desde el menú y completar el asistente.
2. **Tiempo de desbloqueo en tu equipo** (criterio 3): visible al desbloquear; los parámetros elegidos se guardan en `~/.local/share/ssh-manager/vault.json` (`kdf`).
3. **Servidores de prueba sobre Debian 13**: `scripts/test-servers.sh up` (aquí solo se validó la variante Ubuntu: clave, contraseña, SCP clásico y SFTP).
4. **Wayland**: las pruebas se hicieron con Xvfb (X11).

## 5. Problemas detectados

| Problema | Impacto | Propuesta |
|----------|---------|-----------|
| Memoria en reposo: 334 MB PSS (95 MB proceso principal, 217 MB proceso web de WebKit con renderizado por software en Xvfb) | Supera el objetivo RNF-12 (< 180 MB) | Medir en tu equipo con GPU; en la Fase 7 probar ajustes de WebKitGTK. Probablemente haya que revisar el objetivo, porque la mayor parte la consume WebKit |
| Tailwind 4 recorría `target/` (GB de compilación) y agotaba la memoria | Resuelto | Fuentes limitadas a `src/` |
| El empaquetador de Tauri 2.13 añade un complemento de GStreamer no usado | Bajo (≈100 KB) | Revisar en la Fase 8 |
| OpenSSL incluido en el binario | Sus parches no llegan con `apt upgrade` | Nuevo riesgo R-22 |

## 6. Pendiente de ti

- **Q-07**: licencia, mantenedor, identificador de aplicación y repositorio (provisionales: `dev.sshmanager.app`, `Maintainer pending (Q-07) <pending@invalid>`).
- **Q-08**: hardware de referencia.
- Validación en Debian 13 (§4) y aprobación para iniciar la Fase 3.

## 7. Capturas

`capturas/` contiene las 8 pantallas generadas por la prueba E2E (bienvenida, explicación, creación de contraseña, Dashboard claro, Ajustes en español y oscuro, error de desbloqueo, Dashboard oscuro con historial, pantalla bloqueada tras reiniciar).
