# REQUIREMENTS — Requisitos

Prioridad MoSCoW: **M** imprescindible v1 · **S** debería · **C** podría · **W** fuera de v1.
La columna **Fase** remite a `DEVELOPMENT_ROADMAP.md`.

---

## 1. Requisitos funcionales

### 1.1 Seguridad y acceso (RF-SEC)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-SEC-01 | En el primer inicio se muestra una bienvenida, se pide crear la contraseña maestra y confirmarla | M | 2 |
| RF-SEC-02 | La pantalla de creación explica el cifrado en lenguaje sencillo y advierte de que perder la contraseña implica perder los secretos guardados | M | 2 |
| RF-SEC-03 | La contraseña maestra exige una fortaleza mínima (longitud ≥ 12 o frase de paso; medidor de fortaleza; bloqueo de contraseñas triviales) | M | 2 |
| RF-SEC-04 | En cada inicio se muestra la pantalla de desbloqueo; ninguna función principal es accesible sin desbloquear | M | 2 |
| RF-SEC-05 | Cambio de contraseña maestra sin pérdida de datos (re-cifrado de la DEK, no de todos los secretos) | M | 2 |
| RF-SEC-06 | Bloqueo manual (atajo y botón) y bloqueo automático por inactividad configurable | M | 2 |
| RF-SEC-07 | Retardo creciente tras intentos fallidos de desbloqueo | M | 2 |
| RF-SEC-08 | No existe ningún mecanismo de recuperación de secretos; existe un «restablecimiento» que borra todos los secretos tras doble confirmación | M | 2 |
| RF-SEC-09 | Gestión de hosts conocidos: ver huellas aceptadas por la app, eliminar entradas propias, ver entradas del sistema en solo lectura | M | 3 |

### 1.2 Connections Manager (RF-CONN)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-CONN-01 | Crear conexión con: nombre, host (IP o dominio), puerto, usuario, descripción, grupo, método de autenticación, ruta de clave privada, uso de agente, opciones avanzadas y favorito | M | 3 |
| RF-CONN-02 | Métodos de autenticación: agente SSH, clave privada (ruta), contraseña, teclado interactivo; orden configurable | M | 3 |
| RF-CONN-03 | Contraseñas y frases de paso de clave opcionalmente guardadas en el vault; si no se guardan, se piden al conectar | M | 3 |
| RF-CONN-04 | Editar, eliminar (con confirmación) y duplicar conexiones | M | 3 |
| RF-CONN-05 | Probar conexión: resuelve, conecta, verifica host y autentica, mostrando cada paso y el resultado; no abre terminal | M | 3 |
| RF-CONN-06 | Conectar y desconectar; varias sesiones simultáneas, incluso varias al mismo servidor | M | 3 |
| RF-CONN-07 | Buscar por nombre, host, usuario, descripción; filtrar por grupo, favorito y estado | M | 3 |
| RF-CONN-08 | Gestionar favoritos | M | 3 |
| RF-CONN-09 | Importar desde `~/.ssh/config`: vista previa, selección de entradas, informe de directivas no soportadas; nunca modifica el archivo | M | 3 |
| RF-CONN-10 | Historial de conexiones por servidor | M | 3 |
| RF-CONN-11 | Opciones avanzadas: timeout de conexión, keepalive, compresión, host de salto (ProxyJump) a otra conexión guardada, orden de métodos de autenticación | S | 3 |
| RF-CONN-12 | La ruta de clave privada se valida (existe, legible, permisos no permisivos — aviso) sin copiar ni modificar la clave | M | 3 |
| RF-CONN-13 | Exportar conexiones (sin secretos) | C | 7 |

### 1.3 Groups Manager (RF-GRP)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-GRP-01 | Crear, editar y eliminar grupos con nombre, descripción y color | M | 3 |
| RF-GRP-02 | Asociar y desasociar servidores; cada conexión pertenece a 0 o 1 grupo | M | 3 |
| RF-GRP-03 | Al eliminar un grupo, sus conexiones quedan «sin grupo» (nunca se borran) | M | 3 |
| RF-GRP-04 | Marcar un grupo como **sensible**: las operaciones destructivas sobre sus servidores piden escribir el nombre del servidor para confirmar | S | 3 |
| RF-GRP-05 | Administración masiva de servidores | W | — |

### 1.4 Terminal SSH (RF-TERM)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-TERM-01 | Abrir una terminal interactiva con PTY remota asociada a un servidor | M | 4 |
| RF-TERM-02 | Varias terminales simultáneas en pestañas; reordenar, renombrar y cerrar | M | 4 |
| RF-TERM-03 | Indicador de estado por pestaña (conectando, conectada, desconectada, error) y nombre/color del servidor visibles | M | 4 |
| RF-TERM-04 | Copiar y pegar con Ctrl+Shift+C / Ctrl+Shift+V y menú contextual; pegado multilínea con confirmación | M | 4 |
| RF-TERM-05 | Colores ANSI (16, 256 y truecolor), Unicode y aplicaciones a pantalla completa (vim, htop, less, tmux) | M | 4 |
| RF-TERM-06 | Redimensionamiento con propagación del tamaño a la PTY remota | M | 4 |
| RF-TERM-07 | Reconexión manual de una pestaña desconectada | S | 4 |
| RF-TERM-08 | Búsqueda en el scrollback | S | 4 |
| RF-TERM-09 | Preferencias: fuente, tamaño, scrollback, estilo de cursor, tema de colores | S | 7 |
| RF-TERM-10 | Historial de comandos opcional, desactivado por defecto, cifrado, marcado como aproximado | C | 6 |
| RF-TERM-11 | Enlaces detectados que solo se abren con confirmación y solo para http/https | S | 4 |

### 1.5 File Transfer (RF-FT)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-FT-01 | Explorador de dos paneles: local (izquierda) y remoto (derecha) | M | 5 |
| RF-FT-02 | En ambos paneles: navegar, listar archivos y carpetas, tamaño, fecha de modificación, crear carpeta, renombrar, eliminar (con confirmación), refrescar, barra de ruta editable | M | 5 |
| RF-FT-03 | Subir y descargar archivos y carpetas completas | M | 5 |
| RF-FT-04 | Selección múltiple y arrastrar y soltar entre paneles | M | 5 |
| RF-FT-05 | Cola de transferencias con transferencias simultáneas (límite configurable, por defecto 3) | M | 5 |
| RF-FT-06 | Progreso, velocidad, bytes transferidos y tiempo estimado cuando sea calculable | M | 5 |
| RF-FT-07 | Cancelación de una transferencia o de toda la cola | M | 5 |
| RF-FT-08 | Reintentos controlados: automáticos solo ante errores de red transitorios (máx. 3, espera creciente); manuales para el resto | M | 5 |
| RF-FT-09 | Detección de conflictos de nombre con opciones: sobrescribir, omitir, renombrar, aplicar a todos; nunca sobrescribir sin confirmación | M | 5 |
| RF-FT-10 | Protocolo SFTP para navegación y transferencias (por defecto) | M | 5 |
| RF-FT-11 | Protocolo SCP para subida, descarga y copia recursiva, compatible con servidores SCP tradicionales; seleccionable por conexión o por transferencia | M | 5 |
| RF-FT-12 | Si el servidor no ofrece SFTP, el panel remoto pasa a modo «solo SCP» (sin listado, ruta manual) y lo explica | M | 5 |
| RF-FT-13 | Informe claro de resultado por transferencia (completada, parcial, fallida, cancelada) con detalle por archivo | M | 5 |
| RF-FT-14 | Las transferencias interrumpidas por cierre de la aplicación aparecen como «interrumpidas» al reabrir, con opción de reintentar | M | 5 |
| RF-FT-15 | Transferencia directa entre dos servidores remotos | W | — |
| RF-FT-16 | Reanudación de transferencias parciales | W | — |

### 1.6 Remote Monitor (RF-MON)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-MON-01 | Mostrar uso de CPU, RAM usada y disponible, almacenamiento y uso por sistema de archivos, tiempo de actividad e información del SO | M | 6 |
| RF-MON-02 | Actualización periódica configurable (por defecto 5 s, mínimo 2 s); pausa cuando la vista no es visible o la app está bloqueada | M | 6 |
| RF-MON-03 | Sin agentes: solo comandos y archivos estándar del sistema remoto, de una lista cerrada definida en el backend | M | 6 |
| RF-MON-04 | Estrategias alternativas por métrica cuando una fuente no existe | M | 6 |
| RF-MON-05 | Cada métrica tiene estado: disponible, no disponible (con motivo), obsoleta; nunca se inventa un valor | M | 6 |
| RF-MON-06 | Estado general de los servidores en el Dashboard (alcanzable, métricas recientes) | S | 7 |

### 1.7 History & Activity (RF-HIST)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-HIST-01 | Registrar conexiones, desconexiones, intentos fallidos, transferencias, archivos transferidos, operaciones de archivo, eventos de clave de host, errores; con fecha y duración | M | 2 (núcleo) / 6 (UI) |
| RF-HIST-02 | Búsqueda, filtros (tipo, servidor, resultado, rango de fechas) y ordenación | M | 6 |
| RF-HIST-03 | Vista de detalle de cada evento | M | 6 |
| RF-HIST-04 | Limpieza total, por antigüedad o por servidor; retención automática configurable | M | 6 |
| RF-HIST-05 | Exportación a CSV y JSON, sin secretos | S | 6 |
| RF-HIST-06 | Nunca se almacenan contraseñas, claves privadas, frases de paso, tokens ni contenido de autenticación | M | 2 |
| RF-HIST-07 | El historial de comandos es configurable y desactivable (ver RF-TERM-10) | M | 6 |

### 1.8 Dashboard (RF-DASH)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-DASH-01 | Tarjetas: servidores registrados, favoritos, conexiones activas, últimas conexiones, transferencias recientes y en curso, errores recientes, accesos rápidos, estado general | M | 2 (esqueleto) / 7 (completo) |
| RF-DASH-02 | Personalización razonable: mostrar u ocultar tarjetas y reordenarlas | S | 7 |

### 1.9 Settings (RF-CFG)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-CFG-01 | Tema (claro, oscuro, sistema) e idioma | M | 2 |
| RF-CFG-02 | Bloqueo automático y tiempo de inactividad | M | 2 |
| RF-CFG-03 | Preferencias de terminal | S | 7 |
| RF-CFG-04 | Preferencias de transferencia: protocolo por defecto, concurrencia, comportamiento ante conflictos por defecto (siempre preguntar por defecto) | M | 5 |
| RF-CFG-05 | Configuración del historial: retención, historial de comandos on/off | M | 6 |
| RF-CFG-06 | Directorio local predeterminado | M | 5 |
| RF-CFG-07 | Notificaciones de escritorio (fin de transferencia, desconexión inesperada) | S | 7 |
| RF-CFG-08 | Gestión de datos locales: ubicación, tamaño, copia de seguridad cifrada de la base de datos, borrado | S | 7 |
| RF-CFG-09 | Información de versión, licencias de terceros | M | 7 |

### 1.10 Interfaz general (RF-UI)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-UI-01 | Sidebar plegable, panel central, barra de estado con sesiones activas | M | 2 |
| RF-UI-02 | Temas claro y oscuro con morado como color principal; sin tema verde | M | 2 |
| RF-UI-03 | Internacionalización centralizada; ningún texto literal en componentes | M | 2 |
| RF-UI-04 | Idiomas en orden: inglés, español, catalán, gallego, euskera, francés, italiano, portugués | M | 2 (en, es) / 7 (resto) |
| RF-UI-05 | Atajos de teclado documentados y visibles en la ayuda | M | 7 |
| RF-UI-06 | Diseño adaptable desde 1024×640 hasta 4K | M | 7 |

### 1.11 Port knocking (RF-KNOCK, Fase 9)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-KNOCK-01 | Activar o desactivar port knocking por servidor | M | 9 |
| RF-KNOCK-02 | Secuencia ordenada de 1–16 puertos, cada uno TCP o UDP | M | 9 |
| RF-KNOCK-03 | Pausa entre llamadas, espera máxima del puerto SSH, reintentos y pausa entre reintentos | M | 9 |
| RF-KNOCK-04 | Guardar, editar y probar manualmente la secuencia desde el formulario | M | 9 |
| RF-KNOCK-05 | Al conectar: llamar, esperar el puerto, conectar y registrar el resultado; si falla, error claro y ningún intento SSH | M | 9 |
| RF-KNOCK-06 | Servidores sin port knocking: comportamiento idéntico al anterior | M | 9 |
| RF-KNOCK-07 | Solo la secuencia configurada; sin datos sensibles en logs; cancelable; nunca modifica el cortafuegos remoto; no asumir que SSH funciona porque la secuencia terminó | M | 9 |

### 1.12 Operaciones masivas (RF-BULK, Fase 9)

| ID | Requisito | Prio | Fase |
|----|-----------|------|------|
| RF-BULK-01 | Sección «Operaciones masivas» en la barra lateral | M | 9 |
| RF-BULK-02 | Selección por servidores, grupos completos, grupos mixtos y exclusiones, con resumen antes de ejecutar | M | 9 |
| RF-BULK-03 | Comando en varios servidores con concurrencia máxima configurable y progreso por servidor | M | 9 |
| RF-BULK-04 | Por servidor: stdout, stderr, código de salida, duración y servidores desconectados identificados | M | 9 |
| RF-BULK-05 | Cancelar y reintentar fallidos; el éxito de un servidor no implica éxito global | M | 9 |
| RF-BULK-06 | Envío de archivos y carpetas con destino común y destino por servidor, SCP o SFTP, progreso con velocidad y porcentaje, conflictos (sobrescribir, omitir, renombrar), reintento, cancelación y resultado final | M | 9 |
| RF-BULK-07 | Descarga desde varios servidores a carpetas locales separadas | M | 9 |
| RF-BULK-08 | Estados Pendiente, Conectando, En ejecución, Completado, Error y Cancelado, con resumen por estado | M | 9 |
| RF-BULK-09 | Confirmación con el comando exacto, aviso de comandos destructivos, nada se ejecuta al seleccionar, sin contraseñas ni claves en el historial, verificación de host y autenticación normales, sin root ni sudo por defecto, concurrencia limitada, cancelable | M | 9 |

---

## 2. Requisitos no funcionales

### Seguridad
| ID | Requisito |
|----|-----------|
| RNF-01 | Ningún secreto en texto plano en disco, logs, historial, exportaciones ni mensajes de error |
| RNF-02 | Derivación con Argon2id y cifrado autenticado XChaCha20-Poly1305 (ver `SECURITY.md`) |
| RNF-03 | Ninguna clave de host desconocida se acepta sin confirmación explícita; una clave cambiada bloquea la conexión |
| RNF-04 | La aplicación no requiere ni solicita privilegios de root |
| RNF-05 | El frontend no tiene acceso a shell, sistema de archivos ni red salvo a través de comandos del backend validados |
| RNF-06 | Directorios de datos con permisos 0700 y archivos 0600 |

### Rendimiento y recursos
| ID | Requisito | Objetivo |
|----|-----------|----------|
| RNF-10 | Arranque hasta la pantalla de desbloqueo | < 2 s en hardware de referencia |
| RNF-11 | Desbloqueo (Argon2id) | 0,5–1,5 s en hardware de referencia |
| RNF-12 | Memoria en reposo, desbloqueada, sin sesiones | < 280 MiB PSS total (incluido WebKitGTK). *Reformulado el 10-12-2026 al aprobar la Fase 7 (antes < 180 MB, inalcanzable con WebKitGTK; ADR-43).* |
| RNF-13 | Memoria con 5 terminales y 1 transferencia | < 350 MB RSS |
| RNF-14 | Terminal: `cat` de 50 MB sin congelar la interfaz más de 100 ms | Cumplido |
| RNF-15 | Transferencia SFTP en LAN | ≥ 70 % del rendimiento de `sftp` de OpenSSH en el mismo enlace |
| RNF-16 | Ninguna operación de red o disco bloquea el hilo de la interfaz | Cumplido |

### Fiabilidad
| ID | Requisito |
|----|-----------|
| RNF-20 | Ninguna transferencia termina sin estado final registrado y visible |
| RNF-21 | Cada operación sobre un servidor va ligada a un identificador de sesión; es imposible que se ejecute sobre otra sesión |
| RNF-22 | Una sesión caída se detecta (keepalive) y se informa en menos de 30 s |
| RNF-23 | Un fallo de un módulo (p. ej. monitor) no afecta a las demás sesiones |

### Usabilidad y accesibilidad
| ID | Requisito |
|----|-----------|
| RNF-30 | Contraste WCAG 2.2 AA en ambos temas |
| RNF-31 | Navegación completa por teclado y foco visible |
| RNF-32 | El color nunca es el único portador de información (iconos y texto acompañan a los estados) |
| RNF-33 | Mensajes de error con: qué pasó, por qué (si se sabe) y qué puede hacer el usuario |

### Compatibilidad
| ID | Requisito |
|----|-----------|
| RNF-40 | Debian 13 (amd64): soportado y probado |
| RNF-41 | Ubuntu 24.04 LTS y 26.04 LTS (amd64): soportados y probados; otras derivadas: sin garantía |
| RNF-42 | Sesiones X11 y Wayland |
| RNF-43 | Servidores remotos: OpenSSH ≥ 7.4 como referencia; Dropbear con funcionalidad reducida documentada |
| RNF-44 | Monitor: servidores Linux; otros sistemas muestran las métricas como no disponibles |

### Mantenibilidad
| ID | Requisito |
|----|-----------|
| RNF-50 | Módulos con responsabilidades separadas y dependencias en una sola dirección (ver `ARCHITECTURE.md`) |
| RNF-51 | Cobertura de pruebas del núcleo Rust (vault, protocolo SCP, parsers) ≥ 85 % de líneas |
| RNF-52 | Auditoría automática de dependencias en CI (`cargo audit`, `cargo deny`, `npm audit`) |
| RNF-53 | Sin código duplicado entre módulos: utilidades compartidas en un crate común |

---

## 3. Restricciones

- Tauri 2, Rust, React, TypeScript, SQLite, Tailwind CSS, Lucide.
- Solo Linux en v1; distribución principal mediante `.deb`.
- No se instalan servicios permanentes ni se modifica la configuración SSH global.
- No se instalan agentes en los servidores remotos.

## 4. Trazabilidad de los criterios de calidad de la petición

| Criterio | Requisitos que lo cubren |
|----------|-------------------------|
| No almacenar secretos en texto plano | RNF-01, RF-HIST-06 |
| No ejecutar operaciones privilegiadas | RNF-04 |
| No aceptar claves de host desconocidas silenciosamente | RNF-03, RF-SEC-09 |
| No bloquear la interfaz | RNF-14, RNF-16 |
| No perder transferencias silenciosamente | RNF-20, RF-FT-13, RF-FT-14 |
| No mostrar información falsa de monitorización | RF-MON-05 |
| No operar sobre el servidor equivocado | RNF-21, RF-TERM-03, RF-GRP-04 |
| No introducir dependencias innecesarias | `DEPENDENCIES.md` |
| No duplicar código | RNF-53 |
| No sacrificar seguridad por comodidad | `SECURITY.md` completo |
