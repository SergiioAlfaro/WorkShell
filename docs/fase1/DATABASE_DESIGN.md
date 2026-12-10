# DATABASE_DESIGN — Modelo de datos

## 1. Decisiones generales

| Aspecto | Decisión |
|---------|----------|
| Motor | SQLCipher 4 (SQLite cifrado) empaquetado en el binario mediante rusqlite — ADR-06, ADR-08 |
| Cifrado | Base de datos completa con clave en bruto derivada de la DEK (HKDF `sshm/v1/db`); HMAC por página |
| Ubicación | `~/.local/share/workshell/workshell.db`, permisos 0600, directorio 0700 |
| Modo | WAL, `foreign_keys=ON`, `secure_delete=ON` (sobrescribe páginas borradas), `busy_timeout`; tablas `STRICT` |
| Fuera de la BD | `vault.json` (metadatos del vault y contador de fallos) y `prefs.json` (tema, idioma) — ADR-26 |
| Identificadores | UUID v7 en texto (ordenables por tiempo, no revelan recuento) |
| Fechas | Enteros: milisegundos UTC desde época Unix; se formatean en la interfaz según idioma y zona |
| Migraciones | Numeradas, solo hacia delante, aplicadas en una transacción al arrancar; copia de seguridad automática del archivo antes de cada migración |
| Acceso | Un único hilo propietario de la conexión; repositorios por agregado en `sshm-storage` |
| Secretos | Nunca en columnas en claro; solo en la tabla `secrets` cifrados (ver `SECURITY.md`) |

## 2. Diagrama entidad-relación

```mermaid
erDiagram
    VAULT_META ||--o{ SECRETS : "la DEK cifra"
    GROUPS ||--o{ CONNECTIONS : agrupa
    CONNECTIONS ||--o| SECRETS : "contraseña"
    CONNECTIONS ||--o| SECRETS : "frase de paso"
    CONNECTIONS ||--o| CONNECTIONS : "salto (ProxyJump)"
    CONNECTIONS ||--o{ SESSION_HISTORY : registra
    CONNECTIONS ||--o{ TRANSFERS : origina
    TRANSFERS ||--|{ TRANSFER_ITEMS : contiene
    SESSION_HISTORY ||--o{ COMMAND_HISTORY : "contiene (opcional)"
    CONNECTIONS ||--o{ ACTIVITY_EVENTS : "referencia (opcional)"
```

## 3. Tablas

> **Cambio aprobado (Q-01):** con SQLCipher, las tablas `vault_meta` y `security_state` se sustituyen por `vault.json`, porque esos datos se necesitan antes de poder abrir la base de datos. Se conservan aquí como referencia de los campos.

### 3.1 `vault_meta` → `vault.json`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | INTEGER PK | Siempre 1 |
| schema_version | INTEGER | Versión del esquema criptográfico (1) |
| kdf_algorithm | TEXT | `argon2id` |
| kdf_memory_kib | INTEGER | p. ej. 65536 |
| kdf_iterations | INTEGER | p. ej. 3 |
| kdf_parallelism | INTEGER | p. ej. 1 |
| kdf_salt | BLOB(16) | Aleatoria |
| verifier | BLOB(32) | HMAC con la clave de verificación |
| wrapped_dek | BLOB | DEK cifrada con la KEK (incluye etiqueta) |
| wrap_nonce | BLOB(24) | |
| created_at, updated_at | INTEGER | |

### 3.2 `security_state` → `vault.json`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | INTEGER PK | 1 |
| failed_unlock_count | INTEGER | Para el retardo creciente |
| last_failed_unlock_at | INTEGER NULL | |

### 3.3 `secrets`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | TEXT PK | UUID; forma parte del AAD |
| kind | TEXT | `ssh_password`, `key_passphrase` |
| ciphertext | BLOB | Incluye etiqueta Poly1305 |
| nonce | BLOB(24) | Aleatorio por cifrado; se renueva en cada actualización |
| aad_version | INTEGER | Versión del formato de AAD |
| created_at, updated_at | INTEGER | |

No se guardan claves privadas: la conexión solo guarda la ruta.

### 3.4 `groups`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | TEXT PK | |
| name | TEXT NOT NULL UNIQUE (sin distinguir mayúsculas) | |
| description | TEXT | |
| color | TEXT | Identificador de una paleta cerrada (no hex libre) para garantizar contraste |
| is_sensitive | INTEGER (bool) | Confirmaciones reforzadas |
| sort_order | INTEGER | |
| created_at, updated_at | INTEGER | |

### 3.5 `connections`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | TEXT PK | |
| name | TEXT NOT NULL | Nombre identificativo |
| host | TEXT NOT NULL | IP o dominio, validado |
| port | INTEGER NOT NULL | 1–65535, por defecto 22 |
| username | TEXT NOT NULL | |
| description | TEXT | |
| group_id | TEXT NULL FK → groups.id | `ON DELETE SET NULL` |
| auth_methods | TEXT (JSON) | Lista ordenada: `agent`, `publickey`, `password`, `keyboard_interactive` |
| key_path | TEXT NULL | Ruta absoluta a la clave privada |
| password_secret_id | TEXT NULL FK → secrets.id | `ON DELETE SET NULL` |
| passphrase_secret_id | TEXT NULL FK → secrets.id | `ON DELETE SET NULL` |
| agent_forwarding | INTEGER (bool) | Por defecto 0 |
| jump_connection_id | TEXT NULL FK → connections.id | ProxyJump a otra conexión guardada; se impiden ciclos en el servicio |
| transfer_protocol | TEXT | `sftp` (defecto) o `scp` |
| options | TEXT (JSON) | timeout, keepalive, compresión, algoritmos heredados, directorio remoto inicial |
| port_knocking | TEXT (JSON) NULL | Fase 9 (v6): `{enabled, steps[{port, protocol}], delayMs, timeoutMs, retries, retryIntervalMs}`; `NULL` = nunca configurado. Va dentro de la base cifrada; la exportación solo conserva `enabled` |
| is_favorite | INTEGER (bool) | |
| import_source | TEXT NULL | p. ej. `ssh_config:<alias>` |
| last_connected_at | INTEGER NULL | |
| created_at, updated_at | INTEGER | |

Índices: `(group_id)`, `(is_favorite)`, `(name)`, `(last_connected_at DESC)`.

Al eliminar una conexión se eliminan sus secretos asociados (en el servicio, dentro de la misma transacción).

### 3.6 `session_history`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | TEXT PK | |
| connection_id | TEXT NULL FK | `ON DELETE SET NULL` |
| connection_label | TEXT | Copia del nombre y `usuario@host:puerto` en ese momento, para que el historial siga siendo legible tras borrar la conexión |
| purpose | TEXT | `terminal`, `sftp`, `scp`, `monitor`, `test` |
| started_at | INTEGER | |
| ended_at | INTEGER NULL | |
| outcome | TEXT | `connected`, `auth_failed`, `host_rejected`, `host_key_changed`, `network_error`, `closed`, `dropped` |
| error_code | TEXT NULL | Código `AppError` |
| auth_method_used | TEXT NULL | Nunca el secreto |

### 3.7 `transfers`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | TEXT PK | |
| connection_id | TEXT NULL FK | `ON DELETE SET NULL` |
| connection_label | TEXT | |
| protocol | TEXT | `sftp` / `scp` |
| direction | TEXT | `upload` / `download` |
| status | TEXT | `queued`, `running`, `completed`, `partial`, `failed`, `cancelled`, `interrupted` |
| total_bytes | INTEGER NULL | NULL si aún no se conoce |
| transferred_bytes | INTEGER | Actualizado con baja frecuencia (cada ~2 s) para no castigar el disco |
| items_total, items_done, items_failed, items_skipped | INTEGER | |
| retry_count | INTEGER | |
| error_code | TEXT NULL | |
| created_at, started_at, finished_at | INTEGER | |

Al arrancar, cualquier transferencia en `running` o `queued` pasa a `interrupted` (RF-FT-14).

### 3.8 `transfer_items`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | TEXT PK | |
| transfer_id | TEXT FK | `ON DELETE CASCADE` |
| source_path | TEXT | |
| destination_path | TEXT | |
| is_directory | INTEGER (bool) | |
| size_bytes | INTEGER NULL | |
| status | TEXT | `pending`, `done`, `failed`, `skipped`, `cancelled` |
| conflict_resolution | TEXT NULL | `overwrite`, `skip`, `rename` |
| error_code | TEXT NULL | |

### 3.9 `activity_events`

| Columna | Tipo | Notas |
|---------|------|-------|
| id | TEXT PK | |
| occurred_at | INTEGER | |
| category | TEXT | `connection`, `authentication`, `host_key`, `transfer`, `file_operation`, `security`, `application`, `error` |
| action | TEXT | p. ej. `connect`, `disconnect`, `auth_failed`, `host_key_accepted`, `remote_delete`, `vault_unlocked` |
| severity | TEXT | `info`, `warning`, `error` |
| outcome | TEXT | `success`, `failure`, `cancelled` |
| connection_id | TEXT NULL FK | `ON DELETE SET NULL` |
| connection_label | TEXT NULL | |
| session_id | TEXT NULL | |
| transfer_id | TEXT NULL | |
| duration_ms | INTEGER NULL | |
| details | TEXT (JSON) | Saneado; esquema por acción; nunca secretos |

Índices: `(occurred_at DESC)`, `(category, occurred_at)`, `(connection_id, occurred_at)`.
Búsqueda de texto: índice FTS5 sobre `connection_label`, `action` y campos textuales de `details`.

### 3.10 `command_history` (opcional, desactivado por defecto)

| Columna | Tipo | Notas |
|---------|------|-------|
| id | TEXT PK | |
| session_history_id | TEXT FK | `ON DELETE CASCADE` |
| connection_id | TEXT NULL FK | |
| recorded_at | INTEGER | |
| ciphertext | BLOB | Línea de comando cifrada con la DEK |
| nonce | BLOB(24) | |

Sin índice de texto (está cifrado); la búsqueda se hace en memoria tras desbloquear y solo para la sesión o servidor seleccionado.

### 3.11 `settings`

| Columna | Tipo | Notas |
|---------|------|-------|
| key | TEXT PK | Espacio de nombres con puntos: `ui.theme`, `security.auto_lock_minutes`… |
| value | TEXT (JSON) | Validado por `SettingsService` |
| updated_at | INTEGER | |

Incluye la disposición del Dashboard (`dashboard.layout`). Tema e idioma **no** están aquí sino en `prefs.json`, para poder mostrar la pantalla de desbloqueo en el idioma y tema correctos. Claves de la Fase 2: `security.autoLockMinutes`, `security.keepSessionsOnLock`, `history.retentionDays`.

## 4. Retención y limpieza

| Datos | Retención por defecto | Configurable |
|-------|----------------------|--------------|
| `activity_events` | 180 días | Sí (30 días – ilimitado) |
| `session_history` | 180 días | Sí, ligado al anterior |
| `transfers` + `transfer_items` | 90 días | Sí |
| `command_history` | 30 días | Sí |

La purga se ejecuta al desbloquear y una vez al día mientras la app esté abierta. `VACUUM` solo bajo petición del usuario (Ajustes → Datos locales), porque reescribe el archivo completo.

## 5. Integridad y copias de seguridad

- `PRAGMA integrity_check` al arrancar tras una migración y bajo petición.
- `PRAGMA cipher_integrity_check` verifica el HMAC de cada página.
- Copia de seguridad desde Ajustes: copia en caliente del archivo (cifrado) junto con `vault.json`; sin la contraseña maestra no sirve de nada.
- Antes de cada migración: copia automática `workshell.db.bak-<versión>`; se conservan las 3 últimas.

## 6. Migraciones previstas

| Versión | Contenido | Fase |
|---------|-----------|------|
| 1 | `secrets`, `settings`, `activity_events` (implementada) | 2 |
| 2 | `groups`, `connections`, `session_history` (implementada; las conexiones referencian el host de salto con `ON DELETE RESTRICT`) | 3 |
| 3 | `transfers`, `transfer_items` | 5 |
| 4 | `command_history`, FTS5 de actividad (implementada; `command_history` guarda `session_id` y `connection_label` en lugar de una clave ajena a `session_history`, para conservar la etiqueta legible) | 6 |
| 5 | Índice `activity_events(duration_ms, occurred_at DESC, id DESC)` para ordenar el historial por duración (implementada; la página 900 de 100 000 eventos pasa de ~300 ms a ~35 ms) | 8 |
| 6 | `connections.port_knocking` (JSON, opcional) (implementada). Las operaciones masivas no tienen tablas: viven en memoria; sus transferencias guardan `bulkId`, política de conflicto y protocolo fijo dentro del JSON de `transfers.data` | 9 |

## 7. Consultas críticas para el rendimiento

| Consulta | Índice |
|----------|--------|
| Lista de conexiones filtrada por grupo/favorito | `connections(group_id)`, `connections(is_favorite)` |
| Últimas conexiones (Dashboard) | `connections(last_connected_at DESC)` |
| Historial paginado por fecha | `activity_events(occurred_at DESC)` |
| Historial de un servidor | `activity_events(connection_id, occurred_at)` |
| Transferencias recientes | `transfers(created_at DESC)` |
| Historial ordenado por duración | `activity_events(duration_ms, occurred_at DESC, id DESC)` (v5) |
