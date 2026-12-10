# Fase 9 — Plan: Port Knocking, operaciones masivas y documentación PDF

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 10-12-2026 · Base: 0.9.1 (candidata) · Versión resultante: **0.10.0**

La Fase 9 amplía la aplicación después de la candidata 0.9.1. Por eso:
- no se publica nada;
- la 1.0.0 sigue esperando los datos pendientes y la validación humana (`docs/release/CHECKLIST_1.0.0.md`);
- la lista de comprobación de la 1.0.0 tendrá que cubrir también estas dos funciones.

## 1. Análisis del estado actual

| Pieza existente | Dónde | Cómo se reutiliza |
|---|---|---|
| Conexión SSH: resolución, TCP, salto, clave de host, autenticación; pasos con progreso (`Step`) | `crates/sshm-ssh/src/client.rs` (`connect`, `ConnectSpec`) | Port Knocking se integra como un paso más (`Knock`) entre la resolución y el TCP, solo en el salto que se conecta directamente desde este equipo. El TCP que confirma la apertura es el mismo socket que usa SSH: no hay conexión extra. |
| Sesiones: abrir, mensajes de clave de host y credenciales, usuarios de una sesión (*holders*), cierre automático, confirmación tras 3 fallos | `src-tauri/src/services/sessions.rs` | Las operaciones masivas obtienen sesiones con el mismo mecanismo que las transferencias (`session_for`), que se generaliza. Se añade un *token* de cancelación por sesión, para poder cancelar una conexión en curso, también durante el *knocking*. |
| Canales `exec` con salida | `SshSession::exec_output` | Nuevo `exec_capture`: salida estándar y de error por separado, código y señal de salida, límite de tamaño, avance incremental y cancelación. |
| Transferencias SFTP/SCP: cola, paralelismo, reintentos, conflictos, progreso, velocidad, persistencia | `src-tauri/src/services/transfers.rs`, `crates/sshm-transfer` | Cada envío o descarga masiva es una transferencia normal de la cola, por servidor. Se añaden tres opciones a la transferencia: política de conflictos, forzar protocolo y `bulk_id`. |
| Conexiones y grupos | `sshm-core::model`, `repo::connections` | El selector de servidores usa los mismos datos y los grupos sensibles. La configuración de *knocking* se guarda en la conexión (migración v6). |
| Actividad e historial; historial de órdenes cifrado | `services/history.rs`, `repo::activity` | Eventos nuevos (`port_knock_*`, `bulk_command_*`) sin datos sensibles. El texto de una orden masiva solo se guarda en el historial de órdenes cifrado, y solo si está activado. |
| Idiomas (8), pruebas de claves y de textos sin traducir | `src/i18n` | Todos los textos nuevos, en los 8 idiomas. Las pruebas actuales los vigilan. |

No hacen falta dependencias nuevas: `tokio::net` (TCP/UDP), `tokio_util::sync::CancellationToken` y `russh` ya están en el proyecto.

## 2. Funcionalidad A — Port Knocking

### 2.1 Modelo

```text
PortKnocking {
  enabled: bool,
  steps: [ { port: 1..=65535, protocol: tcp | udp } ]   // 1..=16 golpes
  delayMs: 0..=10000          // intervalo entre golpes (200 por defecto)
  timeoutMs: 500..=60000      // espera máxima a que abra el puerto SSH (3000)
  retries: 0..=10             // reintentos de la secuencia completa (2)
  retryIntervalMs: 0..=60000  // pausa entre reintentos (2000)
}
```

- Se guarda en `connections.port_knocking` (JSON, columna nueva, migración v6). La base va cifrada con SQLCipher.
- Cada conexión tiene la suya; sin configuración o con `enabled=false`, la conexión funciona exactamente igual que antes.
- **Exportar conexiones** solo indica si el *knocking* está activado, sin la secuencia: es un secreto compartido. Importar `~/.ssh/config` no crea configuración de *knocking*.
- **Validación en el backend:** rangos de los valores anteriores y **prohibido junto con un host de salto**. Los golpes salen de este equipo y no pueden alcanzar un servidor que solo es accesible a través del salto. Si el propio host de salto tiene *knocking*, se aplica al conectar con él, porque es el salto directo.

### 2.2 Ejecución (en `sshm-ssh::knock`)

1. Se resuelve el nombre del servidor **una vez**. Se usa la primera dirección para los golpes y para SSH, porque el cortafuegos abre la puerta a la dirección de origen hacia ese destino.
2. Para cada golpe:
   - **TCP:** intento de conexión con un límite de 250 ms. Basta con que salga el SYN: «rechazada» y «sin respuesta» son normales.
   - **UDP:** un datagrama vacío.
   - Los errores locales (red inalcanzable, sin ruta, permisos) hacen fallar el intento.
   - Entre golpes se espera `delayMs`.
3. Se intenta la conexión TCP al puerto SSH durante como mucho `timeoutMs`. Si conecta, **ese mismo socket** pasa a SSH. Si no, el intento ha fallado.
4. Tras un fallo se espera `retryIntervalMs` y se repite la secuencia completa, hasta `retries` veces más.
5. **Si todos los intentos fallan:** error `PORT_KNOCK_FAILED`, con el número de intentos y sin ningún intento SSH.
6. **Si el puerto abre:** se sigue con la verificación de la clave de host y la autenticación de siempre. Que la secuencia funcione no garantiza el acceso, y los errores SSH posteriores se muestran como siempre.

**Cancelación:**
- cerrar una sesión que está conectando (botón «Cancelar» del estado de conexión, cerrar la pestaña) cancela su *token*;
- la secuencia se detiene entre golpes, porque no deja nada a medias en el servidor;
- en la prueba manual, el botón «Detener» hace lo mismo.

**Lo que nunca se hace:**
- enviar golpes distintos de los configurados;
- enviar contenido en los datagramas;
- usar *sockets raw* o privilegios;
- tocar el cortafuegos remoto.

### 2.3 Interfaz

- **Formulario de conexión:** pestaña nueva **Port Knocking** con:
  - interruptor de activación;
  - lista de golpes (puerto + TCP/UDP, añadir, quitar, subir y bajar);
  - los cuatro tiempos y el número de reintentos;
  - **Probar secuencia**, que usa los valores del formulario sin guardarlos y envía los golpes solo al servidor de la ficha;
  - un aviso si la conexión usa host de salto.
- **Progreso de conexión y prueba de conexión:** paso nuevo «Port knocking» con el servidor que se está preparando y el intento actual («Preparando web-01: intento 2 de 3»).
- **Ficha de la conexión:** «Port knocking: activado, 3 golpes», sin mostrar los puertos.

### 2.4 Registros

- **Actividad:** `port_knock_succeeded` o `port_knock_failed`, con número de golpes, intentos, duración y origen (conexión o prueba). **Ni puertos ni protocolos**: la secuencia es secreta.
- **Archivo de registro:** las mismas cifras, sin la secuencia.

## 3. Funcionalidad B — Operaciones masivas

### 3.1 Sección nueva

**Operaciones masivas** se añade en el menú lateral después de «Historial», con el icono Lucide `Boxes`. El atajo Ctrl+1…8 pasa a cubrir 8 secciones. La página tiene tres pestañas: **Comandos**, **Enviar archivos** y **Descargar archivos**.

**Selector de servidores**, común a las tres pestañas:
- búsqueda;
- grupos con casilla, que selecciona todo el grupo;
- servidores con casilla;
- servidores de distintos grupos combinables.

Los seleccionados aparecen como «chips» que se pueden quitar uno a uno (excluir). Hay un aviso si alguno pertenece a un grupo sensible. **Seleccionar no ejecuta nada.**

### 3.2 Comandos

- **Formulario:**
  - editor monoespaciado;
  - número máximo de conexiones simultáneas (1–16, 4 por defecto);
  - tiempo máximo por servidor (10 s – 24 h, 10 min por defecto).
- **Confirmación obligatoria** en un diálogo que muestra:
  - la lista de servidores y su número;
  - el **texto exacto** del comando;
  - un **aviso de comando potencialmente destructivo** si coincide con patrones conocidos: `rm -r`, `mkfs`, `dd of=`, `shutdown`, `reboot`, `poweroff`, `halt`, `init 0/6`, redirección a `/dev/sd*`, `chmod -R` o `chown -R` sobre `/`, `userdel`, `iptables -F`, `systemctl stop|disable`, `kill -9 -1`, la bomba de *fork*, `DROP DATABASE`, `truncate`.
- **Doble confirmación:** si hay aviso o algún servidor sensible, hay que escribir el número de servidores para confirmar.
- **Ejecución en el backend:**
  - semáforo con el límite de concurrencia;
  - por servidor: obtener sesión (reutiliza una conectada o abre una nueva con las mismas verificaciones de clave de host y autenticación, incluido el *knocking*) y abrir **un canal `exec` propio**;
  - la orden se ejecuta con el usuario de la conexión. **Nunca se añade `sudo`** ni se cambia de usuario.
- **Estados por servidor:** Pendiente → Conectando → En ejecución → Completado | Error | Cancelado.
  - **Completado** solo si el código de salida es 0;
  - un código distinto de 0, una señal, un tiempo agotado o un fallo de conexión son **Error**, con el motivo;
  - el resultado global nunca se da por bueno porque algún servidor haya funcionado: se muestran los recuentos.
- **Salida:**
  - estándar y de error por separado, en tiempo real (cada 200 ms) y limitadas a 256 KiB por flujo y servidor, con aviso de recorte;
  - se ven el código de salida, la señal y la duración.
- **Cancelación:** de todo o por servidor.
  - las pendientes no empiezan;
  - en las que están conectando se cierra la sesión abierta para ellas;
  - en las que se están ejecutando se envía `TERM` y se cierra el canal. **Limitación:** si el proceso remoto ignora la señal y el cierre, puede seguir en el servidor, y se avisa de ello.
- **Reintentar fallidos:** nueva ejecución con los servidores en Error o Cancelado, el mismo texto y nueva confirmación.
- **Vista general:** recuento por estado, barra de progreso y duración total.

### 3.3 Enviar archivos

- **Archivos y carpetas locales:** selector nativo, múltiple.
- **Destino:** directorio remoto común, con la posibilidad de **cambiarlo por servidor** en la tabla de destinos.
- **Protocolo:** según la conexión (SFTP, o SCP si no hay), **forzar SFTP** o **forzar SCP**.
- **Conflictos:**
  - política «Preguntar», «Sobrescribir», «Omitir» o «Conservar ambos» (renombrar);
  - con «Preguntar» se usa el diálogo actual de la cola;
  - un archivo frente a una carpeta del mismo nombre nunca se sobrescribe y se omite.
- **Funcionamiento:** cada servidor genera una o varias transferencias normales de la cola, una por carpeta de origen, porque la cola exige un único directorio de origen por transferencia.
  - El progreso, el porcentaje, la velocidad, el reintento y la cancelación son los de la cola. Se ven en la vista masiva (filtrada por `bulk_id`) y en la cola general.
  - Reintentar usa `transfer_retry`.
  - Conservan los límites de la cola: transferencias simultáneas globales (Ajustes) y reintentos automáticos.

### 3.4 Descargar archivos

- **Rutas remotas absolutas**, una por línea, iguales para todos los servidores. Se pueden cambiar por servidor.
- **Carpeta local base:** cada servidor descarga en `<base>/<nombre-del-servidor>/`, con el nombre saneado y sufijo `-2`, `-3`… si dos servidores tienen el mismo nombre.
- **Sin conflictos entre servidores:** archivos con el mismo nombre de servidores distintos nunca chocan. Los conflictos con archivos que ya existían en la carpeta local siguen la política elegida.

### 3.5 Seguridad

- Las claves de host, la autenticación, la confirmación tras 3 fallos y los grupos sensibles funcionan como en una conexión normal: la operación masiva usa el mismo camino de conexión.
- **Lo que se guarda:**
  - en la actividad, un evento por servidor y operación (`bulk_command_finished`, más los de transferencia existentes) con estado, código de salida y duración;
  - **ni el texto del comando ni la salida**;
  - el texto solo va al historial de órdenes **cifrado** si el usuario lo tiene activado;
  - ninguna contraseña ni clave privada en ningún registro.
- **Límites:** concurrencia acotada y tamaño de salida acotado.
- **En memoria:** las ejecuciones viven en memoria y se pierden al cerrar la aplicación, porque una salida puede contener datos sensibles. Las transferencias, en cambio, se guardan como siempre.
- **Bloqueo:** con la aplicación bloqueada no se puede iniciar nada. Lo que está en curso sigue, como las transferencias, y la interfaz se oculta.

## 4. Diseño técnico

**Backend (Rust)**

| Archivo | Cambio |
|---|---|
| `crates/sshm-ssh/src/knock.rs` (nuevo) | `KnockPlan`, `KnockStep`, `knock_and_connect`, `send_sequence`; pruebas con escuchas locales |
| `crates/sshm-ssh/src/client.rs` | `ConnectSpec.knock`, `Step::Knock`, `SshError::KnockFailed`, `exec_capture` |
| `crates/sshm-core/src/model.rs`, `error.rs` | `PortKnocking` en `Connection` y `ConnectionInput`; `PORT_KNOCK_FAILED`, `BULK_NOT_FOUND` |
| `crates/sshm-storage` | Migración v6 (`port_knocking`); repositorio |
| `src-tauri/src/services/connections.rs` | Validación, exportación sin secuencia |
| `src-tauri/src/services/sessions.rs` | `knock` en `build_spec`, *token* de cancelación, `session_for` generalizado, `knock_test` |
| `src-tauri/src/services/bulk.rs` (nuevo) | Ejecuciones de comandos y lanzamiento de transferencias masivas |
| `src-tauri/src/services/transfers.rs` | Opciones de transferencia (`conflict_policy`, `protocol`, `bulk_id`) |
| `commands.rs`, `lib.rs`, `command_list.rs`, capacidades | `knock_test`, `knock_test_cancel`, `bulk_command_start`, `bulk_command_cancel`, `bulk_runs_list`, `bulk_run_dismiss`, `bulk_upload_start`, `bulk_download_start` |

**Frontend**

| Archivo | Cambio |
|---|---|
| `src/features/connections/KnockingTab.tsx` | Pestaña de Port Knocking |
| `src/features/bulk/*` | Página, selector, tres pestañas, diálogo de confirmación, detector de comandos destructivos |
| `navigation.ts`, `App.tsx`, atajos | Sección nueva |
| `src/i18n/locales/*/bulk.json` | Espacio de nombres nuevo y claves nuevas en los 8 idiomas |

**Pruebas de servidor:** variante `knock` en `test/ssh-servers` con `knockd` e `iptables` (`NET_ADMIN`):
- el puerto 22 del contenedor está cerrado hasta recibir TCP 7000 → UDP 8000 → TCP 9000;
- sus puertos se publican **solo en 127.0.0.1**;
- ningún tráfico de *knocking* sale del equipo.

## 5. Tareas

1. Plan (este documento).
2. Backend Port Knocking: módulo, modelo, migración, validación, integración en la conexión, prueba manual, cancelación, eventos.
3. Servidor de pruebas `knock`.
4. Backend de operaciones masivas: `exec_capture`, servicio, opciones de transferencia.
5. Interfaz: pestaña de *knocking*, pasos, ficha; página de operaciones masivas; 8 idiomas.
6. Pruebas (§7).
7. Documentación técnica: ADR-48 y ADR-49, requisitos, *roadmap*, estrategia de pruebas, guías de usuario.
8. `SSH_Manager_Documentation_ES.md` y `.pdf` en `docs/`, con capturas reales.
9. Regresión, paquete 0.10.0 e informe.

## 6. Riesgos

| Riesgo | Mitigación |
|---|---|
| Un comando destructivo en muchos servidores | Confirmación con el texto exacto, aviso de patrones peligrosos, doble confirmación con servidores sensibles, nada se ejecuta al seleccionar, sin `sudo` |
| Saturar la red o los servidores | Concurrencia 1–16 (4 por defecto); transferencias limitadas por la cola global |
| Avalancha de preguntas de clave de host o credenciales con muchos servidores | Usan la cola de diálogos existente; se recomienda guardar credenciales o usar el agente. Un servidor que no responde a tiempo falla solo |
| La salida filtra secretos | No se persiste; límite de tamaño; nada en la actividad |
| Proceso remoto que sigue tras cancelar | Se envía `TERM` y se cierra el canal; queda documentado como limitación |
| *Knocking* detrás de NAT o en un salto | Prohibido con host de salto; documentado que el cortafuegos ve la IP pública de este equipo |
| La secuencia se filtra en registros o exportaciones | No se registra; exportación solo con el indicador |
| Falso éxito del *knocking* | Solo cuenta como éxito si el puerto SSH acepta la conexión; SSH puede fallar después y se informa como siempre |
| El servidor de pruebas necesita `NET_ADMIN` | Solo en el contenedor local de pruebas, con los puertos en 127.0.0.1 |

## 7. Pruebas previstas

| Área | Prueba |
|---|---|
| Configuración | Validación de rangos, límites de golpes, prohibición con salto, guardar y editar, conservación por servidor, exportación sin secuencia, migración v6 sobre una base v5 (Rust) |
| Secuencias TCP y UDP | Escuchas locales TCP y UDP que registran el orden y el intervalo de los golpes (Rust, sin red externa) |
| Reintentos y tiempos | Puerto SSH que nunca abre: número exacto de intentos, intervalo entre reintentos y error `PORT_KNOCK_FAILED`, sin conexión SSH; cancelación a mitad de secuencia |
| Integración SSH | Contenedor `knock`: sin golpes, SSH no conecta; con la secuencia correcta, sesión y terminal funcionan; con una secuencia incorrecta falla con `PORT_KNOCK_FAILED` (Rust con OpenSSH real y E2E) |
| Servidores sin *knocking* | Toda la regresión existente sin cambios y una prueba explícita de que no se envía nada |
| Comandos masivos | 4 servidores reales: salida, código, duración; uno con salida distinta de 0 → Error y recuento correcto |
| Concurrencia | Límite 2 con 4 servidores: nunca más de 2 en ejecución (medido con `sleep`) |
| Cancelación | Cancelar todo y por servidor durante `sleep 30`: estado Cancelado, el resto termina |
| Errores individuales | Un servidor inexistente o apagado → Error de conexión; el resto, Completado |
| Transferencias masivas | SCP y SFTP a varios servidores (incluido uno sin SFTP con «según conexión»), destino por servidor, progreso |
| Descargas desde varios servidores | Mismo nombre de archivo en dos servidores → dos carpetas locales distintas, contenidos correctos |
| Conflictos | Políticas sobrescribir, omitir y conservar ambos |
| Reintentos | Transferencia masiva fallida y reintentada |
| Seguridad del historial | Ni el texto del comando, ni la salida, ni los puertos de *knocking* en la actividad, los registros o las exportaciones; texto del comando solo en el historial de órdenes cifrado si está activado |
| Credenciales | Ninguna respuesta del backend contiene secretos (sondas `e2e/security.mjs` ampliadas) |
| Interfaz | vitest del detector de comandos destructivos y del selector; E2E de la página (selección, confirmación, resultados), accesibilidad (axe) y 8 idiomas |
| Regresión | Batería E2E completa (X11 y Wayland) y pruebas de Rust |

## 8. Documentación PDF

`docs/SSH_Manager_Documentation_ES.md` es la fuente mantenible. A partir de ella se genera `docs/SSH_Manager_Documentation_ES.pdf`, con:
- portada, índice, encabezados, pies con número de página;
- los 37 apartados pedidos;
- diagramas (arquitectura, flujo de conexión con *knocking*, operación masiva) generados como SVG desde el propio repositorio;
- **capturas reales** obtenidas con las pruebas E2E.

Lo que no esté implementado o validado se dirá expresamente: por ejemplo, la validación en Debian 13, Ubuntu 26.04 y escritorios reales sigue pendiente. El guion de generación queda en `scripts/docs/` para poder regenerarlo.
