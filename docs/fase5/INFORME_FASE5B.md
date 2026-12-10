# Informe de la Fase 5b: SCP, cola persistente y reintentos

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 9 de diciembre de 2026 · Versión: 0.6.0 · Estado: **aprobada el 9-12-2026.**

## 1. Qué se ha construido

| Área | Resultado |
|------|-----------|
| Cliente SCP | Subida, descarga y carpetas recursivas hablando el protocolo SCP con el `scp` del servidor (ADR-38). Valida todo lo que envía el servidor: formato de cabeceras, longitud de línea, profundidad, nombres sin `/` ni `..`, sin duplicados y con el mismo nombre que se pidió. Escribe en un temporal y lo coloca al final |
| Elección de protocolo | SFTP por defecto. Se usa SCP cuando la conexión está configurada así o el servidor no ofrece SFTP. Cada transferencia muestra una etiqueta *SCP* |
| Modo «solo SCP» | El panel remoto de un servidor sin SFTP lo explica y permite subir a una ruta escrita o descargar rutas pegadas (SCP no permite listar carpetas). Si el servidor tampoco tiene `scp`, el error `SCP_UNAVAILABLE` aparece al momento |
| Cola persistente | Transferencias y detalle por archivo guardados en la base cifrada (migración v3). Si la app está bloqueada, se escriben al desbloquear. Las que no terminaron vuelven como **interrumpidas** con *Reanudar*, que limpia los temporales que quedaron. Nada desaparece hasta que lo descartas (se purgan las de más de 90 días) |
| Reintentos automáticos | Ante un corte de red se reintenta hasta 3 veces (espera de 2, 4 y 8 s), reconectando si hace falta, con cuenta atrás visible. Agotados los intentos, la transferencia queda como **fallida** con el detalle por archivo. Los errores que no son de red no se reintentan (ADR-39) |
| Ajustes | Transferencias simultáneas de 1 a 8 (3 por defecto) y reintento automático activable o desactivable |
| Informe de resultado | Detalle por archivo con botón *Copiar informe*. Reintentar solo lo fallido |
| Pruebas de robustez | Servidores SCP maliciosos simulados (10 casos) y *fuzzing* del parser SCP durante 1 h por objetivo |

## 2. Criterios de aceptación

| # | Criterio | Estado | Evidencia |
|---|----------|--------|-----------|
| 1 | SCP contra OpenSSH sin SFTP: subida, descarga y recursivo con hashes idénticos | ✅ | `scp_round_trip_without_sftp_and_conflicts` (puerto 2203, SFTP desactivado): árbol con nombres Unicode y especiales y un archivo de 20 MB; `sha256sum` en el servidor y tras descargar, con los mismos resultados. Incluye conflictos sustituir/omitir/conservar ambos. También `ssh_scp_through_the_queue_on_a_server_without_sftp` (por la cola de la app) y E2E paso 1 (captura 01) |
| 2 | Sin binario `scp`: `SCP_UNAVAILABLE` claro, sin bloqueo | ✅ | `scp_unavailable_is_a_clear_error` (puerto 2204) comprueba el código y que responde en **menos de 5 s**. E2E: el mensaje aparece en la cola |
| 3 | Servidor malicioso con `../` o nombres distintos: se rechaza y no se escribe fuera | ✅ | `malicious_servers_are_rejected_without_writing_outside`, 10 casos: `../evil`, otro nombre, `../` anidado, carpeta `..`, `/` en el nombre, entrada extra de primer nivel, `E` desbalanceado, nombre duplicado, datos truncados y error remoto. En todos se comprueba que no aparece nada fuera del destino ni con el nombre final |
| 4 | Corte de red: reintento automático (máx. 3) y, si falla, «fallida» con detalle por archivo | ✅ | `docker_network_cut_is_retried_automatically`: se desconecta el contenedor de la red a mitad y se reconecta; la transferencia pasa por *reintentando* y termina completada con el hash correcto. `docker_unreachable_server_fails_after_three_retries`: con el servidor caído agota los 3 reintentos y queda fallida, con el motivo en cada archivo |
| 5 | Cerrar la app con transferencias activas: al reabrir aparecen «interrumpidas» y se pueden reintentar | ✅ | `ssh_saved_transfers_come_back_interrupted_and_resume` y E2E 5b: se mata la aplicación con 2 transferencias en curso, se vuelve a abrir y aparecen como *Interrumpida (se cerró la aplicación)* (captura 02); *Reanudar* las completa sin dejar temporales |
| 6 | 3 transferencias simultáneas a 2 servidores con progreso, velocidad y ETA coherentes | ✅ | `ssh_parallel_limit_and_progress_over_two_servers`: con el límite a 1 y a 3, nunca hay más en curso que el límite; velocidad y ETA concuerdan con bytes y tiempo. E2E: 3 archivos de 1,5 GB a dos servidores a la vez (captura 03, ~63–75 MB/s cada una con su tiempo restante) |
| 7 | *Fuzzing* del parser SCP ≥ 1 h sin fallos | ✅ | `cargo fuzz`, 1 h por objetivo: `scp_receive` **135 220 566** ejecuciones y `scp_header` **4 443 811 098**, sin fallos. Hay un trabajo de CI que lo repite en corto |

Comprobaciones generales:

- clippy, `rustfmt`, ESLint y `tsc` estricto, sin avisos.
- 184 pruebas Rust (4 ignoradas por lentas, ejecutadas aparte), incluidas las de Docker, y 23 de interfaz.
- Cinco suites E2E, todas superadas: smoke (17), conexiones (18), terminal (67), transferencias (29) y transferencias 5b (16).
- `cargo deny` sin avisos y `npm audit` con 0 vulnerabilidades.
- Paquete 0.6.0 (9,1 MB) instalado, arrancado, comprobado en permisos y desinstalado en un Ubuntu 24.04 limpio.

## 3. Errores encontrados y corregidos durante la fase

| Error | Corrección |
|-------|-----------|
| Descargar por SCP un archivo inexistente daba `SCP_PROTOCOL` en vez de `NOT_FOUND` | Se interpreta el aviso del servidor para el elemento de primer nivel |
| Un corte de red no se reintentaba porque el error llegaba sin clasificar | Además del error, se vigila el cierre de la sesión SSH |
| Si fallaba la reconexión, se salía del bucle de reintentos | Ahora cuenta como un intento |
| Las transferencias muy rápidas mostraban totales en 0 | Al terminar, los totales se toman del progreso |
| Reanudar dejaba temporales `.part` de la ejecución anterior | *Reanudar* los borra antes de empezar |

## 4. Decisiones nuevas

- **ADR-38** Cliente SCP propio, validación estricta y modo «solo SCP», con sus limitaciones.
- **ADR-39** Cola persistente, estado «interrumpida», reintentos automáticos y simultaneidad configurable.

## 5. Limitaciones conocidas

| Tema | Detalle |
|------|---------|
| Conflictos por SCP | Se preguntan por elemento de primer nivel, no por archivo (SCP no permite consultar el destino archivo a archivo) |
| Enlaces simbólicos por SCP | El `scp` del servidor los sigue al enviar; con SFTP no se siguen nunca |
| Fusión de carpetas por SCP | No es atómica (`cp -R -p` en el servidor) |
| Reanudar SCP | Repite el elemento completo, no solo lo que faltaba |
| Nombres con salto de línea | No se pueden transferir por SCP |
| Modo «solo SCP» | Sin exploración remota: rutas escritas a mano |
| Interrumpidas antes de calcular el tamaño | Muestran «0 B / 0 B» hasta reanudarlas (captura 02) |
| Fecha de modificación | Sigue sin conservarse con SFTP (como en la 5a) |
| Debian 13 | Sigue sin poder probarse aquí |
| Memoria (RNF-13) | Pendiente para la Fase 7, como se acordó |

## 6. Para tu aprobación

Te pido que valides:

1. ADR-38 y sus limitaciones de SCP.
2. ADR-39: 3 reintentos con 2/4/8 s y purga a los 90 días.
3. El modo «solo SCP» sin exploración remota.

Con tu visto bueno pasamos a la **Fase 6: monitorización sin agente e historial**.

Siguen pendientes de tu parte la validación en Debian 13 y los datos de Q-07/Q-08 (licencia, responsable, identificador y repositorio).

## 7. Cómo reproducir

```
scripts/test-servers.sh up
SSHM_TEST_SSH=1 cargo test --workspace
SSHM_TEST_SSH=1 SSHM_TEST_DOCKER=1 cargo test -p ssh-manager tests_phase5b
cd crates/sshm-transfer && RUSTC_BOOTSTRAP=1 cargo fuzz run -s none -O scp_receive -- -max_total_time=3600
npx tauri build --no-bundle
xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/transfer5b.mjs
```

## 8. Capturas

`capturas/`:

- `p5b-01-scp-mode.png`: modo «solo SCP».
- `p5b-02-interrupted.png`: transferencias interrumpidas tras cerrar la app.
- `p5b-03-three-parallel.png`: 3 transferencias simultáneas a 2 servidores.
