# Informe de la Fase 6: monitorización sin agente e historial

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 9 de diciembre de 2026 · Versión: 0.7.0 · Estado: **aprobada el 10-12-2026.**

## 1. Qué se ha construido

| Área | Resultado |
|------|-----------|
| Crate `sshm-monitor` | Catálogo cerrado de sondas, *parsers* estrictos y respaldos por métrica (ADR-40). Cada muestra ejecuta **un solo canal `exec`** con un script fijo del backend: lee `/proc` con órdenes internas de la shell y solo arranca `uname` y `df` |
| Métricas | CPU por diferencia entre dos lecturas, con gráfico de los últimos 5 minutos. Memoria usada, disponible y total, más intercambio. Almacenamiento por sistema de archivos, sin los virtuales ni los repetidos. Tiempo encendido, carga media y sistema (SO, núcleo, arquitectura, nombre del equipo) |
| Respaldos | Memoria `/proc/meminfo` → `free -k`; discos `df -P -k` → `df -k`; tiempo encendido y carga `/proc` → `uptime`; sistema os-release → `/usr/lib/os-release` → `uname`. Se recuerda qué fuente funciona |
| Nunca un valor inventado | Lo que no se pudo leer en esta muestra aparece como «No disponible» con cada fuente probada y su motivo. Si la sonda entera falla, se atenúa la muestra anterior con «Datos de hace X s». Un servidor que no es Linux o no tiene shell POSIX se indica como tal |
| Vista *Remote Monitor* | Una tarjeta por servidor conectado, con el color del grupo, y selector para conectar otro. Se pausa al salir de la vista, al ocultar la ventana y al bloquear la aplicación. Intervalo configurable de 2 a 60 s (5 por defecto) |
| Historial (backend) | Migración v4: índice de texto FTS5 y tabla `command_history`. Consulta con búsqueda, filtros, orden y páginas; detalle; lista de servidores; limpieza total, por fecha o por servidor (queda registrada); retención al desbloquear, al cambiar los ajustes y cada 6 h; exportación CSV/JSON (ADR-42) |
| Vista *History* | Búsqueda («Servidor, ruta, nombre de archivo, código de error…»), categorías, resultado, servidor y fechas. Orden por cualquier columna, carga al desplazarse, detalle con todos los campos, *Exportar* y *Limpiar* con confirmación |
| Historial de comandos | Desactivado por defecto. Si se activa, guarda cifradas las líneas tecleadas **que la pantalla muestra**: nunca contraseñas ni lo escrito en editores o programas a pantalla completa (ADR-41). Pestaña *Comandos* con búsqueda y borrado total. Solo se exporta marcando una casilla |
| Ajustes | Intervalo del monitor, historial de comandos (activar y retención de 1 a 365 días), además de la retención de actividad que ya existía |
| Servidores de prueba | `busybox` (utilidades BusyBox y ash) y `monitor-lab` (las pruebas le quitan herramientas u ocultan archivos de `/proc`). Los servidores registran cada petición `exec` para contar canales |

## 2. Criterios de aceptación

| # | Criterio | Estado | Evidencia |
|---|----------|--------|-----------|
| 1 | Debian, Ubuntu y Alpine (BusyBox): métricas iguales a las del propio sistema (CPU ±5 puntos, memoria ±1 %) | ✅ con matiz | `readings_match_the_servers_own_within_margin`, con un núcleo cargado al 100 % y comparado con el propio sistema en el mismo intervalo. CPU 50,7 frente a 50,6 % (debian13), 50,4 frente a 50,4 % (ubuntu2404) y 51,9 frente a 51,7 % (busybox). Memoria disponible: diferencias del 0,09 %, 0,07 % y 0,13 % del total. También coinciden el total y el uso de `/` y el tiempo encendido. **Matiz:** sin acceso a Docker Hub, «debian13» y «busybox» se construyen sobre la imagen de Ubuntu; el segundo usa las utilidades y la shell de BusyBox, como Alpine. Validar con Debian 13 y Alpine reales queda pendiente |
| 2 | Si se elimina un comando o archivo, la métrica pasa a «no disponible» con motivo; nunca 0 ni un valor anterior | ✅ | `removed_sources_fall_back_then_become_unavailable` en `monitor-lab`: `/proc/meminfo` oculto, `free` de BusyBox (respaldo), sin `free`, `df` sin `-P` (respaldo `df -k`), sin `df` y `/proc/uptime` oculto. Cada caso muestra las fuentes probadas con su motivo y el resto de métricas sigue funcionando; al restaurar vuelven las fuentes principales. E2E: tarjeta de `lab` sin `df` (captura 01). `docker_frozen_server_reports_probe_failures_then_recovers`: con el servidor congelado no llega ninguna muestra nueva, se informa el fallo y después se recupera |
| 3 | El monitor se pausa al ocultar la vista y al bloquear (recuento de canales `exec`) | ✅ | Contado en el servidor (`sshd` con `LogLevel DEBUG1`): **0 peticiones `exec`** en 10 s con la vista oculta y en 10 s bloqueado, en los tres servidores. En los 8,5 s anteriores hubo entre 4 y 6 con la vista abierta. Prueba Rust con el contador del backend: el número de canales no cambia al detener ni al bloquear |
| 4 | Ningún comando del monitor procede del frontend | ✅ | `monitor_start` solo recibe sesión, `adopt_session` y canal. `ssh_monitor_ignores_any_command_from_the_frontend` lo invoca por IPC con campos extra (`command`, `script`, `sources`) que piden `touch /tmp/sshm-pwned-…`: el archivo no aparece. `commands_come_only_from_the_catalogue`: el servidor simulado rechaza cualquier orden que no sea exactamente un script del catálogo |
| 5 | Historial: 100 000 eventos, búsqueda y filtrado < 300 ms | ✅ | `history_of_100k_events_is_searched_under_300_ms`, con nueve consultas. La mayoría tarda ≤ 11 ms; las más lentas son una palabra presente en todos los eventos (214 ms) y una página a 90 000 eventos ordenando por duración (215 ms) |
| 6 | Exportación CSV/JSON sin secretos; comandos solo si se piden | ✅ | `export_never_contains_secrets_and_commands_only_on_request`: una fila antigua con claves `ssh_password` y `private_key` no aparece en la exportación. Además comprueba el entrecomillado CSV, que una fórmula `=HYPERLINK(…)` queda neutralizada, los permisos 0600 y que los comandos salen solo con la casilla marcada. E2E: ninguna contraseña en los archivos y el JSON con comandos solo cuando se pidieron |
| 7 | Desactivar el historial de comandos detiene el registro al instante; «borrar» elimina todas las filas | ✅ | `command_history_switch_and_clear` comprueba que está desactivado por defecto, que los comandos se cifran (el texto no está en la base), que desactivarlo detiene el registro, que el borrado elimina todas las filas y que no se registra nada bloqueado. En `ssh_command_history_from_a_real_terminal` y en el E2E, en una terminal real: se guarda `echo …` y la orden `read -s`, pero no la contraseña tecleada, ni el texto escrito en vim, ni lo tecleado con el historial desactivado (captura 04) |
| 8 | Retención: se purgan los eventos más antiguos que el límite | ✅ | `retention_purges_old_events_and_commands`: con 30 días quedan los eventos de 1 y 29 días y desaparecen los de 31 y 400; los comandos siguen su propio límite. La limpieza por fecha o total deja el registro «historial limpiado» |

Comprobaciones generales:

- clippy, `rustfmt`, ESLint y `tsc` estricto, sin avisos.
- 242 pruebas Rust (4 ignoradas por lentas), incluidas las de servidores y Docker, y 25 de interfaz.
- E2E, todas superadas: smoke (17), conexiones (18), terminal (67), transferencias (29), transferencias 5b (16) y la nueva de monitor e historial (33).
- *Fuzzing* de los *parsers* del monitor: 30 min, 44 510 990 ejecuciones, sin fallos.
- `cargo deny` sin avisos y `npm audit` con 0 vulnerabilidades.
- Paquete 0.7.0 (8,9 MiB) instalado, arrancado, comprobado en permisos y desinstalado en Ubuntu 24.04 limpio.
- Los 66 comandos protegidos responden `VAULT_LOCKED` mientras la aplicación está bloqueada.

## 3. Errores encontrados y corregidos durante la fase

| Error | Corrección |
|-------|-----------|
| Una línea sin eco (`read -s` no imprime salto de línea) bloqueaba la siguiente en el historial de comandos | Cada salto de línea de la pantalla confirma la primera línea pendiente que coincide y descarta las anteriores |
| El `free` y el `uptime` de procps leen los mismos archivos de `/proc`: ocultarlos no deja usar el respaldo | Se comprueba y se documenta. Ese caso queda «no disponible» con los dos motivos. El respaldo sí sirve con BusyBox (`free` usa `sysinfo`) y con `df` sin `-P` |
| Secuencias de pantalla con desplazamientos enormes podían hacer crecer el modelo de línea | Columna e inserciones acotadas a 8 192 caracteres. Hay prueba con salida hostil |
| La prueba de terminal superó una vez el límite de 100 ms entre fotogramas (116 ms) | Repetida dos veces: 95 y 85 ms. Con el historial de comandos desactivado, el nuevo código no procesa la salida. Lo atribuyo al entorno (retardo del bucle de eventos de 40 ms), pero queda vigilado |

## 4. Decisiones nuevas

- **ADR-40** Monitor sin agente: una sonda por muestra, catálogo cerrado, respaldos, nunca un valor inventado, pausa.
- **ADR-41** Historial de comandos aproximado, solo con eco, cifrado y desactivado por defecto.
- **ADR-42** Búsqueda FTS5, limpieza registrada, retención, exportación con diálogo abierto por el backend.
- `command_history` guarda la sesión y la etiqueta del servidor en vez de una clave ajena a `session_history` (cambio respecto a DATABASE_DESIGN, ya anotado).

## 5. Limitaciones conocidas

| Tema | Detalle |
|------|---------|
| Debian 13 y Alpine reales | Sin acceso a sus imágenes aquí; los contenedores parten de Ubuntu 24.04 (uno con BusyBox) |
| CPU en contenedores | `/proc/stat` es el del anfitrión: en un contenedor se ve el uso de la máquina, no el del contenedor. En un servidor normal no afecta |
| Historial de comandos | Aproximado por diseño: no registra líneas recuperadas solo con las flechas ni escritas mientras salía otra salida. Tras Tab, toma el texto de la pantalla |
| Búsqueda | Encuentra servidor, detalles y el identificador interno de la acción, no su nombre traducido; para eso están las categorías |
| `df` colgado | Un montaje NFS bloqueado hace que la sonda supere los 10 s: la muestra cuenta como fallida |
| Dashboard | El estado de los servidores en el Dashboard (RF-MON-06) está planificado para la Fase 7 |
| Memoria (RNF-13) | Sigue pendiente para la Fase 7 |

## 6. Para tu aprobación

Te pido que valides:

1. ADR-40: una sola sonda por muestra, respaldos y pausa.
2. ADR-41: el historial de comandos aproximado y lo que deliberadamente no registra.
3. ADR-42: limpieza registrada, retención cada 6 h y exportación.
4. Que la validación con Debian 13 y Alpine reales se haga en tu entorno o en la Fase 8.

Con tu visto bueno pasamos a la **Fase 7: configuración y pulido** (6 idiomas restantes, Dashboard completo, accesibilidad y memoria).

Siguen pendientes de tu parte Debian 13 y los datos de Q-07/Q-08 (licencia, responsable, identificador y repositorio).

## 7. Cómo reproducir

```
scripts/test-servers.sh up
SSHM_TEST_SSH=1 SSHM_TEST_DOCKER=1 cargo test --workspace
SSHM_TEST_SSH=1 SSHM_TEST_DOCKER=1 cargo test -p sshm-monitor --test servers -- --nocapture --test-threads=1
cd crates/sshm-monitor && RUSTC_BOOTSTRAP=1 cargo fuzz run -s none -O probe_output -- -max_total_time=1800
npx tauri build --no-bundle
scripts/e2e-monitor-prepare.sh break
SSHM_E2E_SHOTS=/tmp/p6 xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/monitor_history.mjs
scripts/e2e-monitor-prepare.sh count /tmp/p6/p6-pause-windows.json
scripts/e2e-monitor-prepare.sh restore
```

## 8. Capturas

`capturas/`:

1. Monitor con tres servidores (uno sin `df`).
2. Historial filtrado por servidor.
3. Detalle de un evento.
4. Historial de comandos (sin la contraseña tecleada).
5. Exportar.
6. Limpiar.
