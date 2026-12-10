# ARCHITECTURE — Arquitectura técnica

## 1. Visión de conjunto

WorkShell es un único proceso de escritorio Tauri 2. El backend Rust contiene toda la lógica, el acceso a red, a disco y a secretos. El frontend React solo presenta datos y solicita operaciones a través de comandos IPC tipados y validados.

```mermaid
flowchart TB
    subgraph WebView["WebView (WebKitGTK 4.1)"]
        direction TB
        Pages[Páginas / features]
        Stores[Estado cliente<br/>zustand]
        IPC_TS[Cliente IPC tipado]
        XT[xterm.js]
        Pages --> Stores --> IPC_TS
        XT --> IPC_TS
    end

    subgraph Backend["Proceso Rust (Tauri 2 + tokio)"]
        direction TB
        CMD[Capa de comandos Tauri<br/>validación + autorización]
        subgraph Services["Servicios de aplicación"]
            AUTH[AppLock / Vault]
            CONN[ConnectionService]
            SESS[SessionManager]
            TERM[TerminalService]
            XFER[TransferService + cola]
            FS[LocalFsService]
            MON[MonitorService]
            HIST[ActivityService]
            CFG[SettingsService]
        end
        subgraph Infra["Infraestructura"]
            SSHC[sshm-ssh<br/>russh · known_hosts · agente · config]
            SCP[Cliente SCP propio]
            SFTP[russh-sftp]
            STO[sshm-storage<br/>rusqlite + migraciones]
            CRY[sshm-vault<br/>argon2 · chacha20poly1305]
            LOG[tracing + redacción]
        end
        CMD --> Services
        Services --> Infra
    end

    IPC_TS <-- "invoke / Channel" --> CMD
    SSHC <--> NET[(Red / servidores)]
    STO <--> DISK[(~/.local/share/workshell)]
```

## 2. Principios arquitectónicos

1. **Dependencias en una dirección:** frontend → comandos → servicios → infraestructura. La infraestructura no conoce Tauri.
2. **Núcleo testeable sin interfaz:** toda la lógica vive en crates sin dependencia de Tauri; la app Tauri solo cablea.
3. **Operaciones tipadas:** no existe ningún comando «ejecutar texto». El monitor usa un catálogo cerrado de lecturas; la terminal envía bytes a un canal PTY ya abierto, no comandos.
4. **Identidad explícita:** toda operación remota lleva `session_id`; el backend comprueba que la sesión existe, está viva y pertenece a la conexión indicada.
5. **Secretos con vida corta:** se descifran justo antes de usarse y se borran de memoria tras la autenticación.
6. **Asíncrono por defecto:** tokio para red; SQLite en un hilo dedicado; cálculo Argon2 en `spawn_blocking`.

## 3. Organización del código (workspace Cargo)

Estructura propuesta (descriptiva; se creará en la Fase 2):

| Crate / carpeta | Responsabilidad | Depende de |
|-----------------|-----------------|-----------|
| `crates/sshm-core` | Tipos de dominio (Connection, Group, Session, Transfer…), identificadores, `AppError` y códigos de error, utilidades comunes, trait de eventos de actividad | — |
| `crates/sshm-vault` | Derivación de claves, envoltura de la DEK, cifrado/descifrado de secretos, tipos con borrado seguro | core |
| `crates/sshm-storage` | Conexión SQLite, migraciones, repositorios por agregado | core |
| `crates/sshm-ssh` | Envoltura de russh: conexión, autenticación (agente, clave, contraseña, teclado interactivo), verificación de host, known_hosts, ProxyJump, importación de `~/.ssh/config`, canales PTY y exec | core |
| `crates/sshm-transfer` | Cliente SFTP (sobre russh-sftp), cliente SCP propio, cola, conflictos, reintentos, progreso | core, ssh |
| `crates/sshm-monitor` | Catálogo de sondas, parsers de `/proc` y salidas estándar, estrategias de respaldo | core, ssh |
| `src-tauri` | Arranque, estado de la aplicación, comandos IPC, capacidades, eventos, integración con el sistema (notificaciones, portapapeles) | todos |
| `src` (frontend) | React + TypeScript organizado por features | — |

Frontend, organizado por funcionalidad:

| Carpeta | Contenido |
|---------|-----------|
| `src/app` | Shell, enrutado, proveedor de tema e i18n, guardián de bloqueo |
| `src/features/<módulo>` | dashboard, connections, groups, terminal, transfer, monitor, history, settings, lock |
| `src/shared/ui` | Componentes reutilizables (botón, diálogo, tabla, toast, badge de servidor) |
| `src/shared/ipc` | Cliente IPC tipado: un único punto que llama a `invoke` |
| `src/i18n/locales/<lang>` | Archivos de traducción por espacio de nombres |

Los tipos compartidos Rust↔TypeScript se generarán automáticamente a partir de los tipos Rust (ADR-14), para que el contrato IPC no se duplique a mano.

## 4. Servicios del backend

| Servicio | Responsabilidad principal |
|----------|---------------------------|
| **AppLock / Vault** | Estado `Uninitialized → Locked → Unlocked`; temporizador de inactividad; custodia de la DEK en memoria protegida |
| **ConnectionService** | CRUD de conexiones y grupos, validación, duplicado, importación de config |
| **SessionManager** | Abre, mantiene y cierra sesiones SSH; una tarea (actor) por sesión; keepalive; publica cambios de estado |
| **TerminalService** | Abre canales PTY sobre una sesión, enruta bytes, redimensiona, aplica batching y contrapresión |
| **TransferService** | Cola persistente, planificador con concurrencia limitada, ejecución SFTP/SCP, conflictos, reintentos |
| **LocalFsService** | Operaciones de archivos locales validadas (listar, crear carpeta, renombrar, eliminar a la papelera cuando sea posible) |
| **MonitorService** | Muestreo periódico por sesión con sondas tipadas; cálculo de deltas de CPU |
| **ActivityService** | Recibe eventos de todos los servicios, los sanea y los persiste |
| **SettingsService** | Preferencias con valores por defecto y validación |

### 4.1 Modelo de sesión

```mermaid
flowchart LR
    C[Conexión guardada] -->|connect| S1[Sesión A<br/>actor tokio]
    C -->|connect| S2[Sesión B]
    S1 --> CH1[Canal PTY · terminal 1]
    S1 --> CH2[Canal PTY · terminal 2]
    S1 --> CH3[Subsistema SFTP]
    S1 --> CH4[Exec · monitor]
    S2 --> CH5[Exec scp -t · transferencia SCP]
```

- Una **sesión** es una conexión SSH autenticada. Por defecto, terminal, SFTP y monitor del mismo servidor **reutilizan** la misma sesión (multiplexación de canales), lo que evita autenticarse varias veces.
- El usuario puede forzar una sesión nueva («Nueva sesión independiente»).
- Cada sesión es un actor: recibe órdenes por un canal `mpsc` y publica su estado. No se comparte el manejador russh entre tareas sin pasar por el actor.
- Límite de canales por sesión configurable (por defecto 10) para no superar `MaxSessions` del servidor (10 por defecto en OpenSSH); si se alcanza, se abre otra sesión.

### 4.2 Estados de sesión

```mermaid
stateDiagram-v2
    [*] --> Connecting
    Connecting --> VerifyingHost
    VerifyingHost --> AwaitingUserHostDecision: host desconocido
    AwaitingUserHostDecision --> Authenticating: aceptado
    AwaitingUserHostDecision --> Closed: rechazado
    VerifyingHost --> Failed: clave cambiada
    VerifyingHost --> Authenticating: clave conocida
    Authenticating --> AwaitingUserCredential: falta secreto / teclado interactivo
    AwaitingUserCredential --> Authenticating
    Authenticating --> Connected
    Authenticating --> Failed
    Connected --> Disconnected: caída / keepalive
    Connected --> Closed: cierre usuario
    Disconnected --> Connecting: reconectar
    Failed --> [*]
    Closed --> [*]
```

## 5. Contrato IPC

### 5.1 Mecanismos

| Mecanismo | Uso |
|-----------|-----|
| **Comandos** (`invoke`) | Petición-respuesta: CRUD, conectar, listar directorio, iniciar transferencia |
| **Canales** (`tauri::ipc::Channel`) | Flujos ordenados y frecuentes de un solo consumidor: salida de terminal, progreso de transferencia, muestras del monitor |
| **Eventos globales** | Cambios de estado que interesan a varias vistas: sesión conectada/caída, aplicación bloqueada, nuevo evento de actividad |

Los canales se prefieren a los eventos para los flujos porque conservan el orden y no son difusión global.

### 5.2 Catálogo de comandos (resumen)

| Dominio | Comandos |
|---------|----------|
| Vault | `vault_status`, `vault_initialize`, `vault_unlock`, `vault_lock`, `vault_change_password`, `vault_reset` |
| Conexiones | `connections_list`, `connection_get`, `connection_create`, `connection_update`, `connection_delete`, `connection_duplicate`, `connection_test`, `ssh_config_preview`, `ssh_config_import` |
| Grupos | `groups_list`, `group_create`, `group_update`, `group_delete`, `group_assign` |
| Sesiones | `session_open(connection_id, confirm_retry)` (tras 3 fallos de autenticación en 5 min responde `AUTH_RETRY_CONFIRM` hasta que el usuario confirma, SECURITY §4), `session_close`, `sessions_list`, `host_key_decision`, `credential_response` |
| Known hosts | `known_hosts_list`, `known_host_remove` (solo entradas propias) |
| Terminal | `terminal_open(session_id, cols, rows, adopt_session)`, `terminal_attach(id, channel)` (reenvía el búfer y luego la salida en vivo), `terminal_input(id, data)`, `terminal_resize`, `terminal_ack(id, generation, bytes)`, `terminal_rename`, `terminal_close`, `terminals_list`; evento `sshm://terminal` (ADR-31) |
| Archivos locales | `local_home`, `local_list`, `local_mkdir`, `local_rename`, `local_delete(paths, permanently)` |
| Panel remoto (SFTP) | `remote_open(session_id, adopt_session)`, `remote_close`, `remote_list`, `remote_mkdir`, `remote_rename`, `remote_delete(session_id, paths, confirm_name)` |
| Archivos remotos | `remote_list`, `remote_mkdir`, `remote_rename`, `remote_delete`, `remote_stat` |
| Transferencias | `transfer_start`, `transfer_resolve_conflict(transfer_id, conflict_id, decision, apply_to_all)`, `transfer_cancel`, `transfer_cancel_all`, `transfer_retry`, `transfer_results`, `transfer_dismiss`, `transfers_list`; evento `sshm://transfer` con el progreso a ~4 Hz (ADR-35). Estados: `queued`, `running`, `waiting_conflict`, `retrying`, `completed`, `partial`, `failed`, `cancelled`, `interrupted`; cada transferencia indica protocolo (SFTP/SCP), intento y hora del siguiente reintento. Cola persistente y reintentos automáticos (ADR-38, ADR-39) |
| Monitor | `monitor_start(session_id, adopt_session, channel)`, `monitor_stop(session_id)`; el canal recibe `sample`, `probe_failed` o `ended`. El intervalo viene de los ajustes y el script, del catálogo del backend (ADR-40) |
| Historial | `activity_query(query)`, `activity_get`, `activity_servers`, `activity_clear(scope)`, `activity_export(format, query, include_commands)` (diálogo abierto por el backend), `command_history(server, text)`, `command_history_clear` (ADR-41, ADR-42) |
| Ajustes | `settings_get`, `settings_update` (incluye `transfers.maxParallel` 1–8, `transfers.autoRetry`, `monitor.intervalSeconds` 2–60, `history.commandsEnabled` y `history.commandsRetentionDays`; desde la Fase 7 también `terminal.font`, `terminal.fontSize` 10–28, `terminal.scrollback`, `terminal.cursor`, `terminal.cursorBlink`, `terminal.theme`, `notifications.transfers`, `notifications.disconnects` y `dashboard.layout`, ADR-44) |
| Port knocking (Fase 9) | `knock_test(test_id, input)`, `knock_test_cancel(test_id)`; paso `knock` en `sshm://connect-progress` con `attempt: [n, m]` (ADR-48) |
| Operaciones masivas (Fase 9) | `bulk_command_check`, `bulk_command_start(input)`, `bulk_upload_start`, `bulk_download_start`, `bulk_cancel`, `bulk_retry_transfers`, `bulk_runs_list`, `bulk_run_dismiss`; eventos `sshm://bulk` (ejecución completa al cambiar un estado) y `sshm://bulk-output` (trozos de salida cada 200 ms con su desplazamiento) (ADR-49) |
| Datos locales | `data_info` (rutas y tamaños), `data_backup` (copia cifrada en una carpeta elegida en un diálogo del backend), `connections_export` (JSON sin secretos) (ADR-44) |

Todos los comandos salvo `vault_status`, `vault_initialize`, `vault_unlock` y lectura de tema/idioma **rechazan la llamada si la aplicación está bloqueada** (comprobación centralizada en un guardián común, no en cada comando).

### 5.3 Permisos de Tauri

- Solo se registran los plugins imprescindibles (ver `DEPENDENCIES.md`). **No** se usan los plugins `shell` ni `fs`.
- Archivo de capacidades único para la ventana principal con la lista explícita de comandos permitidos.
- CSP estricta: sin orígenes remotos, sin `eval`, sin scripts en línea; todos los recursos (fuentes incluidas) empaquetados.
- Navegación de la WebView bloqueada a orígenes externos; los enlaces se abren en el navegador del sistema tras confirmación, a través de un comando del backend que solo acepta `http`/`https`.

## 6. Flujos principales

### 6.1 Conexión con verificación de host

```mermaid
sequenceDiagram
    participant UI
    participant CMD as Comandos
    participant SM as SessionManager
    participant SSH as sshm-ssh
    participant KH as known_hosts
    participant V as Vault
    UI->>CMD: session_open(connection_id)
    CMD->>SM: abrir sesión
    SM->>SSH: TCP + negociación (directo o vía ProxyJump)
    SSH->>KH: comprobar clave del host
    alt clave conocida y coincide
        KH-->>SSH: OK
    else host desconocido
        SSH-->>UI: evento HostKeyPrompt (huella SHA-256, tipo, host)
        UI->>CMD: host_key_decision(aceptar una vez / aceptar y recordar / rechazar)
    else clave distinta
        SSH-->>UI: HostKeyChanged (conexión abortada)
    end
    SM->>SSH: autenticación (orden configurado)
    alt agente
        SSH->>SSH: firmar con SSH_AUTH_SOCK
    else clave/contraseña guardada
        SM->>V: descifrar secreto (vida corta)
        V-->>SM: secreto en búfer protegido
    else secreto no guardado
        SSH-->>UI: CredentialPrompt
        UI->>CMD: credential_response
    end
    SSH-->>SM: autenticado
    SM-->>UI: SessionConnected(session_id)
```

### 6.2 Terminal

```mermaid
sequenceDiagram
    participant X as xterm.js
    participant CMD as Comandos
    participant TS as TerminalService
    participant CH as Canal PTY remoto
    X->>CMD: terminal_open(session_id, cols, rows)
    X->>CMD: terminal_attach(terminal_id, Channel)
    CMD->>TS: abrir canal
    TS->>CH: pty-req (TERM=xterm-256color) + shell
    loop salida
        CH-->>TS: bytes
        TS-->>X: lotes binarios por Channel (≤ 16 ms o 64 KiB)
        X->>CMD: terminal_ack(bytes procesados)
    end
    X->>CMD: terminal_input(terminal_id, bytes)
    CMD->>TS: escribir en canal
    X->>CMD: terminal_resize(cols, rows)
    TS->>CH: window-change
```

- La PTY vive en el **servidor** (petición `pty-req` del protocolo SSH); no hace falta una PTY local porque no se lanza ningún proceso local.
- **Contrapresión:** el backend agrupa la salida y deja de leer del canal SSH si el frontend acumula más de N lotes sin confirmar; así un `cat` enorme no satura la WebView.
- Copiar/pegar mediante el plugin de portapapeles para evitar las restricciones de `navigator.clipboard` en WebKitGTK/Wayland.

### 6.3 Transferencia

```mermaid
sequenceDiagram
    participant UI
    participant TQ as TransferService
    participant P as Planificador
    participant E as Motor SFTP/SCP
    UI->>TQ: transfer_enqueue(origen, destino, protocolo, session_id)
    TQ->>TQ: expandir carpetas → lista de elementos, persistir
    TQ->>E: comprobar conflictos en destino
    alt conflicto
        TQ-->>UI: ConflictPrompt
        UI->>TQ: transfer_resolve_conflict(decisión, aplicar a todos?)
    end
    P->>E: ejecutar (máx. N simultáneas)
    loop progreso
        E-->>UI: bytes, velocidad, ETA (Channel, ~4 Hz)
    end
    alt error transitorio de red
        P->>E: reintento con espera creciente (máx. 3)
    end
    E-->>TQ: estado final por elemento
    TQ-->>UI: resultado (completada / parcial / fallida / cancelada)
```

- Escritura a **archivo temporal + renombrado** en destino (local y SFTP) para no dejar archivos a medias con el nombre final. En SCP no es posible renombrar atómicamente en remoto; se documenta y, si falla, el elemento queda marcado como «posiblemente incompleto».
- Los conflictos se resuelven **antes** de transferir cada elemento, nunca después.

### 6.4 Monitor

- El monitor abre canales `exec` sobre la sesión existente con un **catálogo cerrado** de sondas (lectura de `/proc/stat`, `/proc/meminfo`, `/proc/uptime`, `/etc/os-release`, `df -P -k`, `uname -srm`), con `LC_ALL=C` para salida predecible.
- Para cada métrica existe una cadena de respaldo (p. ej. RAM: `/proc/meminfo` → `free -k`); si todas fallan, la métrica queda **no disponible con motivo**.
- La CPU se calcula como diferencia entre dos muestras de `/proc/stat`; la primera muestra muestra «calculando».
- Las salidas se analizan en Rust con parsers estrictos y probados con *fuzzing*; nada de la salida remota llega al frontend sin analizar.

## 7. Bloqueo de la aplicación

```mermaid
stateDiagram-v2
    [*] --> Uninitialized: primer arranque
    Uninitialized --> Unlocked: crear contraseña maestra
    [*] --> Locked: arranques posteriores
    Locked --> Unlocked: contraseña correcta
    Unlocked --> Locked: manual / inactividad
```

Al bloquear:
1. La DEK se borra de memoria.
2. La interfaz se sustituye por la pantalla de desbloqueo y se vacían los estados de cliente con datos sensibles (contenido de terminales en pantalla, listados remotos).
3. Comportamiento de sesiones activas según ajuste (ADR-19): **mantener** (por defecto) o **cerrar al bloquear**. Las transferencias en curso continúan en ambos casos.
4. Las sesiones mantenidas no pueden recibir órdenes hasta desbloquear (el guardián de comandos lo impide).

## 8. Gestión de errores

- Un único tipo `AppError` en `sshm-core` con **código estable** (p. ej. `SSH_HOST_KEY_CHANGED`, `AUTH_ALL_METHODS_FAILED`, `SFTP_UNAVAILABLE`, `TRANSFER_CONFLICT`, `VAULT_LOCKED`), categoría, si es reintentable y detalles saneados.
- El frontend traduce el código a un mensaje localizado; el backend **no** envía textos de interfaz.
- Los errores de librerías se convierten en el límite de cada crate; nunca se propaga un mensaje de una librería que pueda contener rutas o datos sensibles sin pasar por el saneado.
- Cada error relevante genera un evento de actividad.

## 9. Logs y observabilidad

- `tracing` con salida a archivo rotativo en `~/.local/state/workshell/logs/` (0600), nivel `info` por defecto, `debug` activable temporalmente desde Ajustes.
- **Redacción obligatoria:** los tipos secretos no implementan `Debug`/`Display` legibles; los campos marcados como sensibles se sustituyen por `[REDACTED]`; prueba automática que busca secretos conocidos en los logs generados durante las pruebas.
- Los logs técnicos y el historial de actividad son cosas distintas: el historial es para el usuario (base de datos), los logs son para diagnóstico.

## 10. Concurrencia

| Componente | Modelo |
|------------|--------|
| Red SSH | runtime tokio multihilo de Tauri; un actor por sesión |
| SQLite | un hilo propietario de la conexión de escritura, con cola de órdenes; lecturas en el mismo hilo (volumen bajo) |
| Argon2id | `spawn_blocking` |
| Hashing / cifrado de secretos | en línea (microsegundos) |
| Sistema de archivos local | `tokio::fs` / `spawn_blocking` para recorridos recursivos |
| Cola de transferencias | semáforo con N permisos; cancelación mediante tokens |

## 11. Rutas y datos locales (XDG)

| Tipo | Ruta |
|------|------|
| Base de datos | `~/.local/share/workshell/workshell.db` |
| known_hosts propio | `~/.local/share/workshell/known_hosts` |
| Logs | `~/.local/state/workshell/logs/` |
| Caché | `~/.cache/workshell/` |

Se respetan `XDG_DATA_HOME`, `XDG_STATE_HOME` y `XDG_CACHE_HOME` si están definidos.

## 12. Extensibilidad futura (sin coste en v1)

- La abstracción de sesión no depende de detalles de Linux salvo rutas XDG y `SSH_AUTH_SOCK`, aisladas en un módulo de plataforma.
- El motor SSH queda detrás de una interfaz interna en `sshm-ssh`, lo que permitiría cambiarlo sin tocar servicios ni interfaz (mitigación de R-01).
