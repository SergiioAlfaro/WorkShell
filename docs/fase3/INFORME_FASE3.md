# Informe de la Fase 3 — Gestión de conexiones

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 9 de diciembre de 2026 · Versión: 0.3.0 · Estado: **entregada, pendiente de tu validación.**

## 1. Qué se ha construido

| Área | Resultado |
|------|-----------|
| Prueba técnica de russh | Superada en sus 16 puntos ([SPIKE_RUSSH.md](SPIKE_RUSSH.md)) |
| Crate `sshm-ssh` | Cliente russh (conexión, verificación de host, autenticación por agente, clave, contraseña y teclado interactivo, ProxyJump encadenado, keepalive), `known_hosts` de OpenSSH (nombres cifrados, `[host]:puerto`, comodines, negación, `@revoked`, `@cert-authority`) e importación de `~/.ssh/config` |
| Datos | Migración v2 (grupos, conexiones, historial por servidor); actualización desde v1 probada con copia previa |
| Conexiones | Crear, editar, eliminar, duplicar (vuelve a cifrar los secretos con identificadores nuevos), favoritos, búsqueda y filtros; validación de host, usuario, puertos, rutas y ciclos de salto |
| Secretos | Contraseña y frase de paso opcionales, cifradas con la DEK dentro de la base cifrada; la interfaz solo sabe si existen, nunca su valor |
| Grupos | Nombre único sin distinguir mayúsculas, descripción, color de paleta cerrada sin verdes, **grupo sensible** (borrar exige escribir el nombre) |
| Sesiones | Abrir varias a la vez (también al mismo servidor), estados en vivo, detección de caídas, cierre; se mantienen al bloquear (Q-03) o se cierran si lo configuras |
| Diálogos de seguridad | Host desconocido (*Rechazar* tiene el foco; Esc no lo cierra), clave cambiada (sin forma de continuar), contraseña, frase de paso, teclado interactivo; caducan a los 3 min y se cancelan al bloquear |
| Prueba de conexión | Pasos en vivo: nombre, red, salto, identidad, autenticación, SFTP, SCP |
| Hosts conocidos | Ajustes → Seguridad: lista de todas las fuentes; solo se pueden borrar las entradas propias |
| Importación | Vista previa con avisos, «ya guardada», grupo de destino, enlace automático de `ProxyJump` entre alias importados |
| Dashboard | Recuentos reales, favoritos con botón *Conectar*, últimas conexiones, sesiones activas |
| Interfaz | Página Connections (grupos, lista, detalle con historial), formulario en 3 pestañas, selector de archivo de clave nativo, avisos (toasts), barra de estado con sesiones; textos en inglés y español |

## 2. Criterios de aceptación

| # | Criterio | Estado | Evidencia |
|---|----------|--------|-----------|
| 1 | Informe de la prueba técnica aprobado | ⏳ Pendiente de ti | Superada; ver SPIKE_RUSSH.md |
| 2 | Conexión con agente, ed25519, RSA con frase de paso, contraseña y teclado interactivo | ✅ | Pruebas `openssh.rs` 4–7 |
| 3 | Host desconocido: nunca sin decisión; «aceptar y recordar» solo escribe el archivo propio salvo la casilla | ✅ | `learn_writes_app_file_only_unless_asked`, `rejected_and_changed_host_keys`, E2E paso 3 |
| 4 | Clave cambiada: conexión abortada, sin forma de continuar | ✅ | `ssh_changed_key_and_test_report`, E2E paso 5 (captura 05) |
| 5 | Entradas con nombre cifrado reconocidas | ✅ | `hashed_known_hosts_from_openssh` |
| 6 | ProxyJump a través del bastión, verificando ambos saltos | ✅ | `proxy_jump_verifies_both_hops` |
| 7 | 10 sesiones a 3 servidores sin bloquear; cerrar una no afecta al resto | ✅ | `ten_simultaneous_sessions` (motor). Todas las operaciones son asíncronas; en la interfaz se probaron 2 sesiones simultáneas |
| 8 | Caída de red detectada en < 30 s | ✅ | 24,2 s (keepalive 8 s × 2 + vigilancia cada 2 s) |
| 9 | Importación con `Include`, comodines y `Match`; informe; archivo intacto | ✅ | `import_ssh_config`, 8 pruebas del parser, *fuzzing* |
| 10 | Ninguna contraseña en logs, historial ni base de datos en claro | ✅ | `crud_secrets_groups_and_favorites` + búsqueda en todos los archivos del E2E (logs incluidos) |
| 11 | Borrar un grupo deja sus conexiones sin grupo | ✅ | `groups_and_connections`, `crud_…` |

Reglas comunes: clippy y ESLint sin avisos · `tsc` estricto · 123 pruebas Rust (25 de ellas contra OpenSSH real) + 16 de interfaz + 2 E2E (17 + 19 comprobaciones) · `cargo audit`: 0 vulnerabilidades · `cargo deny` y `npm audit` limpios · paquete 0.3.0 instalado y desinstalado en Ubuntu 24.04 limpio.

Los 27 comandos protegidos responden `VAULT_LOCKED` estando bloqueada, comprobado a través del IPC real.

## 3. Errores encontrados y corregidos durante la fase

| Error | Cómo se encontró | Corrección |
|-------|------------------|-----------|
| La respuesta «Aceptar y recordar» no llegaba al backend: serde renombra las variantes de un enum pero no sus campos (`also_user_file` frente a `alsoUserFile`), y la interfaz ignoraba el error | Prueba E2E | `rename_all_fields`, prueba del formato JSON y aviso visible si una respuesta falla |
| El diálogo de seguridad cerraba el de prueba que estaba debajo | Prueba E2E | Un diálogo no se cierra cuando la interacción ocurre dentro de otro diálogo |
| El foco inicial no caía en *Rechazar* (Radix lo movía al primer elemento) | Prueba E2E | Foco explícito en la acción segura |
| ts-rs no importaba tipos escritos a mano | `tsc` | Estructuras espejo tipadas |

## 4. Decisiones nuevas

- **ADR-29** Los enums del contrato IPC con campos usan `rename_all_fields = "camelCase"` y tienen prueba de formato JSON.
- **ADR-30** Parser propio de `~/.ssh/config` (resuelve ADR-11). **ADR-21** resuelta: `ring`.
- **Navegación (Q-06, propuesta por defecto):** *Groups* abre Connections con el panel de grupos; la gestión de grupos vive en ese panel.
- Las conexiones importadas usan el orden de autenticación agente → clave (si hay `IdentityFile`) → contraseña.
- Un host de salto en uso no se puede borrar; se informa de qué conexiones lo usan.

## 5. Limitaciones y pendientes

| Tema | Detalle |
|------|---------|
| Terminal y transferencias | «Conectar» abre la sesión SSH. La terminal llega en la Fase 4 y aprovechará esas sesiones |
| Copiar huella | Usa el portapapeles del navegador; en la Fase 4 se pasa al complemento de portapapeles |
| No soportado en v1 | GSSAPI, `ProxyCommand`, `ProxyJump a,b` en una línea, certificados de host |
| Debian 13 | Sigue sin poder probarse aquí. Los servidores de prueba se construyeron sobre Ubuntu 24.04 |
| Pendiente de ti | Aprobar la prueba técnica, validar en Debian 13 (`scripts/test-servers.sh up` + E2E), Q-07 y Q-08 |

## 6. Cómo reproducir

```
scripts/test-servers.sh up
SSHM_TEST_SSH=1 cargo test --workspace
npx tauri build --no-bundle
xvfb-run -a node e2e/connections.mjs
```

## 7. Capturas

`capturas/`: formulario (autenticación), servidor desconocido, prueba superada, conectado, clave cambiada, hosts conocidos, borrado en grupo sensible.
