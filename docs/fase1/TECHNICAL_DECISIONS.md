# TECHNICAL_DECISIONS — Registro de decisiones

Formato: contexto → decisión → alternativas → consecuencias.

**Estado (9-12-2026):** aprobadas por el usuario al cerrar la Fase 1. Q-01 (SQLCipher), Q-03 (mantener sesiones) y Q-05 (cian) respondidas; Q-07 sigue pendiente de datos. Las ADR-25 a ADR-28 se añadieron durante la Fase 2.

---

## ADR-01 · Tauri 2 + React + TypeScript

**Decisión:** se confirma el stack propuesto (Tauri 2, versión 2.12 en el momento de redactar).
**Alternativas:** Electron (más memoria, incumple «bajo consumo»); GTK4 nativo en Rust (sin React, interfaz más costosa de construir); egui/Slint (menos maduros en accesibilidad e i18n).
**Consecuencias:** dependencia de WebKitGTK 4.1 en Linux, con particularidades de renderizado según el controlador gráfico (R-05).

---

## ADR-02 · Motor SSH: russh (Rust puro) como motor único

**Contexto:** la petición pide comparar OpenSSH del sistema, bibliotecas Rust, agente y SFTP.

| Criterio | OpenSSH del sistema (procesos `ssh`/`sftp`/`scp`) | libssh2 (`ssh2-rs`) | **russh** |
|----------|--------------------------------------------------|--------------------|-----------|
| Verificación de host con diálogo propio | Difícil: el aviso llega como texto por la PTY del proceso | Posible | **Nativo: callback** |
| Usar contraseñas del vault | Requiere `SSH_ASKPASS` y un ayudante externo; frágil | Posible | **Directo** |
| Progreso estructurado de transferencias | Analizar la salida de texto de `scp`/`sftp` | Sí | **Sí** |
| Varios canales en una autenticación | Con ControlMaster (socket en disco) | Sí | **Sí** |
| Asíncrono (tokio) | Procesos | Bloqueante, hilos | **Nativo** |
| Compatibilidad con `~/.ssh/config` completo, FIDO, GSSAPI | **Completa** | Parcial | Parcial (subconjunto importado; FIDO vía agente; sin GSSAPI) |
| Madurez de seguridad | **Máxima** | Media, ritmo lento de algoritmos nuevos | Media: numerosos avisos de seguridad en 2026, corregidos en versiones recientes |
| Dependencia en tiempo de ejecución | `openssh-client` | libssh2 + OpenSSL | Ninguna |

**Decisión:** **russh** para conexión, terminal (canal PTY), SFTP (russh-sftp), SCP (canal exec) y monitor (canal exec). Integración con el agente del sistema mediante `SSH_AUTH_SOCK`.

**Motivo:** los requisitos centrales de seguridad y UX (diálogo de huellas, nunca aceptar silenciosamente, contraseñas cifradas en el vault, progreso fiable, una sola autenticación por servidor) se cumplen de forma directa y comprobable. Con procesos `ssh` habría que analizar texto y añadir ayudantes externos para contraseñas, lo que es más frágil y menos seguro.

**Mitigaciones del riesgo (R-01):**
- Versión mínima fijada en la última corregida (≥ 0.65.2; existe ya la 0.66) y vigilancia de avisos en CI.
- Spike de una semana al inicio de la Fase 3 con criterios de salida.
- Motor detrás de una interfaz interna en `sshm-ssh`; un cambio de motor no afecta a servicios ni interfaz.
- Pruebas contra OpenSSH real en contenedores.

**Lo que se pierde:** GSSAPI/Kerberos, `Match exec` y otras directivas avanzadas de `ssh_config`, `ProxyCommand` arbitrario (posible en v1.x). Se documentan en la ayuda.

---

## ADR-03 · SFTP mediante russh-sftp

**Decisión:** cliente SFTP de russh-sftp sobre la sesión russh. Es el protocolo **por defecto** para navegar y transferir.
**Alternativa:** implementar SFTP propio (innecesario).
**Consecuencia:** la navegación remota depende de que el servidor tenga el subsistema SFTP (lo habitual en OpenSSH).

---

## ADR-04 · SCP: cliente propio sobre canal exec

**Contexto:** desde OpenSSH 9.0 el comando `scp` usa SFTP por debajo; el protocolo SCP tradicional sigue disponible con `-O`, está considerado menos seguro y algunas distribuciones permiten desactivarlo. La petición exige implementarlo para servidores con SCP tradicional.

**Decisión:** implementar el protocolo SCP tradicional (modos fuente y sumidero, recursivo) en `sshm-transfer` sobre un canal exec (`scp -t` / `scp -f` en el servidor), con:
- validación estricta de cada respuesta y nombre recibido (defensa contra servidores maliciosos);
- argumentos de ruta escapados para el shell remoto (SCP los pasa por el shell);
- máquina de estados probada con *fuzzing*.

**Alternativas:** lanzar `scp -O` del sistema (rompe ADR-02, progreso por análisis de texto); no implementar SCP (incumple el requisito).

**Consecuencias:** SCP no permite listar directorios: con SCP la navegación remota sigue usando SFTP si existe; si no existe, modo «solo SCP» con ruta manual. La interfaz recomienda SFTP y muestra SCP como opción de compatibilidad.

---

## ADR-05 · Terminal: xterm.js + PTY remota + canales IPC

**Decisión:** xterm.js 6 en la WebView; el backend abre un canal SSH con petición de PTY (`TERM=xterm-256color`) y shell. Salida por `tauri::ipc::Channel` en lotes binarios con contrapresión; entrada por comando. Complementos: fit, search, web-links (con confirmación), unicode11. **Sin** complemento de portapapeles (bloquea OSC 52). Renderizador DOM/canvas por defecto; WebGL opcional porque en WebKitGTK depende del controlador gráfico.

**Aclaración:** no hace falta una PTY local (p. ej. `portable-pty`): no se ejecuta ningún proceso local; la PTY la crea el servidor.

**Alternativas:** lanzar `ssh` en una PTY local (rechazado por ADR-02); eventos globales en lugar de canales (desordenados y de difusión).

---

## ADR-06 · SQLite con rusqlite

**Decisión:** rusqlite con SQLite incluido en el binario, migraciones versionadas, un hilo propietario de la conexión.
**Alternativas:** sqlx (asíncrono, macros con verificación en compilación pero más dependencias y complejidad de compilación offline); plugin SQL de Tauri (expone SQL al frontend, contrario a RNF-05).

---

## ADR-07 · Criptografía: Argon2id + HKDF + XChaCha20-Poly1305 con cifrado por envoltura

**Decisión:** detallada en `SECURITY.md` §3. Crates de RustCrypto (`argon2`, `chacha20poly1305`, `hkdf`, `sha2`, `hmac`) con `zeroize` y `secrecy`.
**Elección XChaCha20-Poly1305 frente a AES-256-GCM:** nonces aleatorios de 192 bits sin riesgo práctico de colisión (en GCM, 96 bits obliga a contadores o a limitar el número de cifrados), rendimiento constante sin aceleración AES y menor riesgo de canales laterales en implementaciones software.
**Alternativas:** Stronghold (plugin de Tauri; más pesado y con su propio formato); llavero del sistema vía Secret Service (no cumple «contraseña maestra» y depende del escritorio; posible complemento futuro).

---

## ADR-08 · Alcance del cifrado: base de datos completa con SQLCipher (aprobada, Q-01)

**Decisión aprobada:** toda la base de datos se cifra con SQLCipher (incluidos inventario de servidores, ajustes e historial). Dentro de ella, contraseñas, frases de paso e historial de comandos se cifran además campo a campo con la DEK (defensa en profundidad). La clave de SQLCipher se deriva de la DEK con HKDF (`sshm/v1/db`) y se pasa en modo de clave en bruto.
**Consecuencias:** los metadatos del vault (`vault.json`) y las preferencias visibles antes de desbloquear (`prefs.json`: tema, idioma) viven fuera de la base de datos; perder la contraseña maestra implica perder **todos** los datos de la aplicación (ver SECURITY §3.5). SQLCipher se compila con OpenSSL incluido en el binario para no depender del nombre del paquete libssl de cada distribución.

Comparación que llevó a la decisión:

| | Campo a campo (propuesto) | SQLCipher |
|--|--------------------------|-----------|
| Protege el inventario frente a A1 | No | Sí |
| Dependencias | Solo RustCrypto | SQLCipher + OpenSSL o libcrypto empaquetada |
| Leer tema/idioma antes de desbloquear | Directo | Requiere almacén aparte |
| Búsqueda FTS en historial | Sí | Sí |
| Complejidad de migraciones y copias | Baja | Media |


---

## ADR-09 · known_hosts: lectura del sistema, escritura en archivo propio

**Decisión:** leer `/etc/ssh/ssh_known_hosts` y `~/.ssh/known_hosts`; escribir las aceptaciones en `~/.local/share/workshell/known_hosts` (formato OpenSSH), con casilla opcional para añadir también a `~/.ssh/known_hosts`.
**Motivo:** cumple «respetar known_hosts» y «no modificar la configuración SSH» a la vez. Escribir directamente en `~/.ssh/known_hosts` es lo que hace OpenSSH, pero modifica un archivo del usuario sin que lo haya pedido.
**Pendiente de confirmar (Q-04).**

---

## ADR-10 · Agente SSH del sistema

**Decisión:** usar `SSH_AUTH_SOCK` heredado de la sesión de escritorio (gcr-ssh-agent en GNOME, ssh-agent de systemd de usuario, KDE, etc.). Recomendado como método preferente en la interfaz. Si no hay agente, la opción aparece deshabilitada con explicación.
**Consecuencia:** las claves FIDO (`sk-*`) funcionan solo a través del agente.

---

## ADR-11 · `~/.ssh/config`: importación, no sincronización

**Decisión:** importación puntual con vista previa; el archivo nunca se modifica. Se importan `HostName`, `Port`, `User`, `IdentityFile`, `ProxyJump` (si el destino también se importa), `ServerAliveInterval`, `Compression`. `Include` se sigue; `Match` y comodines no generan conexiones y se informan.
**Parser:** se evaluará en el spike de la Fase 3 entre `russh-config` y `ssh2-config`; si ninguno cubre los casos de prueba, parser propio limitado al subconjunto anterior.
**Alternativa descartada:** leer `~/.ssh/config` en cada conexión (comportamiento menos predecible y difícil de mostrar en la interfaz).

---

## ADR-12 · Frontend: estado y navegación

**Decisión:** zustand para estado de cliente (ligero, sin boilerplate); React Router para la navegación interna; Vite como empaquetador. Sin librerías de componentes pesadas: componentes propios sobre primitivas accesibles sin estilo (Radix UI) para diálogos, menús y pestañas.
**Alternativas:** Redux Toolkit (más ceremonia), TanStack Query (útil, pero los datos vienen por IPC y canales; se reevaluará si aparece caché compleja).

---

## ADR-13 · Superficie IPC mínima

**Decisión:** comandos tipados + canales + eventos (ARCHITECTURE §5). Sin plugins `shell`, `fs`, `sql`, `http`. Plugins usados: `dialog` (selector de clave privada y de directorio por defecto), `clipboard-manager` (terminal), `notification` (fin de transferencias), `opener` (abrir enlaces http/https tras confirmación).
**Consecuencia:** el frontend no puede hacer nada que el backend no haya previsto y validado.

---

## ADR-14 · Tipos compartidos generados desde Rust

**Decisión:** generar las definiciones TypeScript de los tipos del contrato IPC a partir de los tipos Rust (ts-rs; alternativa tauri-specta), comprobando en CI que el archivo generado está al día.
**Motivo:** evita que frontend y backend diverjan (RNF-53).

---

## ADR-15 · Logs con tracing y redacción

**Decisión:** `tracing` + `tracing-subscriber` + `tracing-appender` con rotación diaria y 7 archivos; redacción por tipos (ver SECURITY §10).

---

## ADR-16 · Compilación sobre Debian 12

**Decisión:** ver `PACKAGING.md` §3. Evita el problema de glibc que impediría ejecutar en Ubuntu 24.04 un binario compilado en Debian 13.

---

## ADR-17 · Monitor con catálogo cerrado de sondas

**Decisión:** ver ARCHITECTURE §6.4. Ningún texto de comando viaja desde el frontend.

---

## ADR-18 · Historial de comandos heurístico, opcional y cifrado

**Contexto:** en una terminal real no se puede saber con fiabilidad qué comando se ejecuta: autocompletado, historial del shell, editores y programas interactivos alteran la línea.
**Decisión:** desactivado por defecto. Si se activa, se registra la línea de entrada reconstruida al pulsar Intro **solo fuera de la pantalla alternativa** (no dentro de vim, htop, etc.) y se marca como «aproximado». Cifrado con la DEK.
**Alternativa:** leer `~/.bash_history` remoto (invasivo y dependiente del shell; rechazado).
**Si no aporta valor suficiente**, se puede retirar de la v1 sin afectar al resto (está como prioridad C).

---

## ADR-19 · Sesiones al bloquear la aplicación

**Decisión aprobada (Q-03):** por defecto se **mantienen** las sesiones y transferencias, ocultando todo el contenido; ajuste «Mantener las sesiones SSH abiertas al bloquear» para quien prefiera cerrarlas.

---

## ADR-20 · Reutilización de sesión por servidor

**Decisión:** terminal, SFTP y monitor del mismo servidor comparten sesión salvo petición explícita, con límite de canales por sesión.
**Motivo:** una sola autenticación, menos conexiones y menos riesgo de activar protecciones como fail2ban.

---

## ADR-21 · Backend criptográfico de russh

**Contexto:** russh exige elegir `ring` o `aws-lc-rs`.
**Decisión:** decidir en el spike de la Fase 3 con preferencia por `ring` (compilación más simple, sin CMake) siempre que cubra los algoritmos necesarios; `aws-lc-rs` como alternativa.

---

## ADR-22 · Escritura atómica de transferencias

**Decisión:** archivo temporal oculto en el directorio destino + renombrado al terminar (local y SFTP). En SCP no hay renombrado remoto: se documenta la limitación.

---

## ADR-23 · Un grupo por conexión

**Decisión:** relación 0..1 (el requisito habla de «Grupo» en singular). Etiquetas múltiples quedan para versiones futuras.

---

## ADR-24 · Color de éxito no verde

**Decisión aprobada (Q-05):** cian para «conectado/completado», siempre con icono y texto. En el tema claro se usa #0E7490 (no #0891B2) para alcanzar contraste AA sobre blanco.

---

## ADR-25 · Parámetros de Argon2id calibrados en cada equipo

**Contexto:** con 64 MiB y 3 pasadas la derivación tardó 0,1 s en el equipo de desarrollo, muy por debajo del objetivo de 0,5–1,5 s (RNF-11).
**Decisión:** al crear o cambiar la contraseña se mide el equipo y se usan 128 MiB y entre 3 y 12 pasadas para acercarse a 1 s. Los parámetros se guardan con el vault; nunca bajan de la base de RFC 9106. Medido en la Fase 2: 128 MiB × 8 pasadas = 0,51 s.

## ADR-26 · Metadatos del vault y preferencias fuera de la base de datos

**Decisión:** `vault.json` (sal, parámetros, verificador, DEK envuelta, contador de intentos fallidos) y `prefs.json` (tema, idioma, barra lateral), ambos 0600 y escritos de forma atómica. Los eventos de actividad producidos con la aplicación bloqueada (p. ej. intentos fallidos) se guardan en memoria y se escriben al desbloquear.

## ADR-27 · Versión mínima de Rust 1.94

**Decisión:** Tauri 2.13 exige una versión de Rust más reciente que la prevista; se fija 1.94 (la misma que en otros proyectos del usuario). Desarrollo y pruebas con Rust 1.97.

## ADR-28 · Lista única de comandos IPC

**Decisión:** `src-tauri/command_list.rs` clasifica cada comando como público o protegido. `build.rs` genera un permiso por comando y la capacidad concede exactamente esos; una prueba comprueba que todo comando está clasificado y otra invoca cada comando protegido a través del IPC real (con su ACL) estando bloqueada.

## ADR-29 · Enums del contrato IPC

**Contexto:** en la Fase 3 la decisión «Aceptar y recordar» no llegaba al backend: `rename_all` de serde renombra variantes pero no los campos de las variantes.
**Decisión:** todo enum con campos que cruce el IPC lleva `rename_all_fields = "camelCase"` y una prueba que fija su forma JSON. La interfaz nunca descarta en silencio el error de una respuesta.

## ADR-30 · Parser propio de `~/.ssh/config` (cierra ADR-11)

**Decisión:** parser propio limitado al subconjunto importado (Host, Include con comodines, HostName, Port, User, IdentityFile con `%h %u %r %d`, ProxyJump, ServerAliveInterval, ConnectTimeout, Compression), con «el primer valor gana» y avisos de todo lo demás. Evita una dependencia para un uso puntual y se prueba con *fuzzing*.

**ADR-21 resuelta:** backend criptográfico `ring` (prueba técnica superada, ver `docs/fase3/SPIKE_RUSSH.md`).

## ADR-31 · Terminal: búfer circular y control de flujo por créditos

**Decisión:** cada terminal tiene dos tareas: una lee la shell y otra escribe (teclas y cambios de tamaño), para que un servidor que deja de leer la entrada nunca bloquee la salida. La salida se guarda en un búfer circular de 2 MiB por terminal (sirve para restaurar la pantalla al desbloquear) y se envía a la WebView como bytes sin JSON, en lotes de ≤ 64 KiB, con como mucho 512 KiB sin confirmar; xterm.js confirma lo que ya ha procesado. Si la interfaz va más de 2 MiB por detrás, se deja de leer del servidor. Al bloquear se deja de enviar a la WebView; la salida sigue llegando al búfer.

**Matiz conocido:** russh confirma la ventana SSH al recibir los datos, no al consumirlos, así que una pausa larga de lectura detiene también los demás canales de esa conexión. El búfer es lo bastante grande para que solo ocurra con una interfaz realmente bloqueada.

**Sesiones:** abrir una terminal reutiliza la sesión conectada del servidor; si no la hay, se abre una que se cierra con la última de sus terminales. Desconectar una sesión deja sus terminales en «Desconectado» con el contenido, y *Reconectar* abre una shell nueva en la misma pestaña.

## ADR-32 · `freezePrototype` desactivado

**Decisión:** se desactiva la opción `freezePrototype` de Tauri. xterm.js 6 incluye código de VS Code que asigna propiedades como `toString`, `name` o `message` a objetos propios; con los prototipos congelados esas asignaciones lanzan una excepción (el *override mistake* de JavaScript) y la interfaz no llega a arrancar. Parchear la biblioteca sería frágil.

**Lo que sigue protegiendo la WebView:** CSP estricta (solo scripts empaquetados, sin `eval` ni orígenes remotos), capacidades limitadas a los comandos propios, ningún plugin con acceso a shell o archivos, y validación en el backend de todo lo que llega por IPC. **Aprobada (Q-09, 9-12-2026).**

## ADR-33 · Portapapeles y enlaces a través de comandos propios

**Decisión:** la WebView no recibe permisos de los plugins de portapapeles ni de *opener*. Usa comandos propios (`clipboard_read_text`, `clipboard_write_text`, `open_external_url`) que solo funcionan desbloqueada; el de enlaces solo acepta URL absolutas `http`/`https` sin credenciales y la interfaz pide confirmación antes. Todo pegado, también el del botón central o el menú, pasa por la confirmación multilínea.

## ADR-34 · Sesiones compartidas con «usuarios»

**Decisión:** cada sesión SSH lleva la lista de quién la usa (terminales, panel remoto, transferencias). Una sesión abierta con *Conectar* se mantiene hasta que el usuario la cierra; una abierta por una terminal o por el panel remoto se cierra sola cuando su último usuario la suelta. Así, terminal, explorador y transferencias del mismo servidor comparten una única conexión (ARCHITECTURE §4.3) sin dejar conexiones huérfanas.

## ADR-35 · Motor de transferencias

**Decisión:** crate `sshm-transfer`. Cada transferencia expande la selección (sin seguir enlaces simbólicos en ningún sentido; se informan como «no transferidos»), cuenta de antemano los conflictos para ofrecer «aplicar a los N siguientes», pregunta **antes** de tocar cada elemento y copia a un archivo temporal oculto (`.nombre.sshm-XXXX.part`) que se renombra al final. Sustituir usa `posix-rename@openssh.com` (atómico) en remoto y `rename` en local; cuando no se sustituye, la descarga se coloca con `hard_link`, que falla si el destino apareció entretanto: nunca se pisa nada sin decisión. Cancelar borra el temporal. Las carpetas se crean con permisos de trabajo y reciben los del origen al final. Cada transferencia usa su propio canal SFTP para que explorar siga siendo fluido; hasta 3 a la vez. Reintentar repite solo los elementos fallidos o cancelados.

## ADR-36 · El panel remoto pertenece a la ventana

**Decisión:** al bloquear se cierra el canal SFTP del panel remoto (la interfaz se destruye y nada sobre servidores queda en memoria del frontend); las transferencias en curso siguen con su propio canal y su cola se restaura al desbloquear. Una pregunta de conflicto pendiente vive en el estado de la transferencia, así que reaparece tras desbloquear.

## ADR-37 · Arrastrar archivos desde el escritorio desactivado en v1

**Decisión:** `dragDropEnabled: false` en la ventana: el arrastre interno entre paneles usa HTML5 y no se aceptan archivos arrastrados desde otras aplicaciones (evita que la WebView reciba rutas del sistema sin pasar por los comandos validados). Candidato para una versión posterior.

## ADR-38 · Cliente SCP propio y modo «solo SCP»

**Decisión:** cliente SCP en `sshm-transfer::scp` que habla el protocolo clásico con el `scp` del servidor por un canal `exec` (`scp -r -t -- destino` para subir, `scp -r -f -- origen` para descargar). Se usa cuando el servidor no ofrece SFTP o la conexión está configurada como SCP; antes se comprueba `command -v scp` y, si falta, se devuelve `SCP_UNAVAILABLE` al momento.

**Validación estricta de lo que envía el servidor:** cabeceras `C`/`D`/`E`/`T` con formato exacto, líneas de 4 KiB como máximo, profundidad máxima 64, nombres sin `/`, sin `.`/`..`, sin duplicados, y el elemento de primer nivel debe llamarse exactamente como el pedido (otro nombre o una segunda entrada se rechazan). La descarga se escribe con `O_EXCL` dentro de un temporal oculto y solo se coloca al final, así que un servidor malicioso no puede escribir fuera del destino. Parser sometido a *fuzzing* (1 h por objetivo, sin fallos).

**Subida:** se envía con un nombre temporal y luego `mv -f` (sustituir) o, para fusionar carpetas, `cp -R -p` + borrado del temporal.

**Limitaciones aceptadas (SCP no ofrece más):** los conflictos se preguntan por elemento de primer nivel, no por archivo; el `scp` del servidor sigue los enlaces simbólicos al enviar; la fusión de carpetas no es atómica; reanudar una descarga SCP repite el elemento completo; los nombres con salto de línea no se pueden transferir. El modo «solo SCP» del panel remoto no permite explorar: se escribe la ruta de destino o las rutas a descargar.

## ADR-39 · Cola persistente, reintentos y estado «interrumpida»

**Decisión:** cada transferencia y sus elementos se guardan en la base cifrada (migración v3, tablas `transfers` y `transfer_items`); si está bloqueada, las escrituras esperan en memoria y se vuelcan al desbloquear. Al desbloquear, las que no habían terminado aparecen como **interrumpidas** con *Reanudar*, que borra los temporales `.nombre.sshm-*.part` que hubieran quedado; nada desaparece hasta que el usuario lo descarta (se purgan las de más de 90 días). Un corte de conexión (detectado también por el cierre de la sesión SSH) se reintenta automáticamente hasta 3 veces con espera de 2, 4 y 8 s, reconectando si hace falta; los fallos al reconectar cuentan como intentos. Agotados, la transferencia queda **fallida** con el detalle por archivo. Los errores que no son de red (permisos, espacio, conflicto cancelado) no se reintentan. Transferencias simultáneas configurables de 1 a 8 (3 por defecto) y reintento automático desactivable en Ajustes.

## ADR-40 · Monitor sin agente: catálogo cerrado, una sola sonda por muestra

**Decisión:** crate `sshm-monitor`. Cada muestra ejecuta **un único canal `exec`** con un script fijo compilado en el backend (`exec sh -c '…'`, válido con bash, dash, BusyBox ash, zsh, fish o tcsh como shell de inicio). El script lee los archivos de `/proc` con órdenes internas de la shell y solo arranca `uname` y `df` (más `free` o `uptime` cuando hace falta un respaldo). Cada sección va delimitada por un *nonce* aleatorio para que el contenido de un archivo no se confunda con una marca. La interfaz solo elige la sesión: `monitor_start(session_id, adopt_session, canal)` no acepta ningún texto que llegue al servidor (probado enviando un campo `command` adicional).

**Respaldos por métrica** (RF-MON-04): CPU `/proc/stat` (por diferencia entre dos lecturas, la primera es «calculando»); memoria `/proc/meminfo` → `free -k`; discos `df -P -k` → `df -k`; tiempo encendido `/proc/uptime` → `uptime`; carga `/proc/loadavg` → `uptime`; sistema os-release → `/usr/lib/os-release` → `uname`. Se recuerda qué fuente funciona (cada 60 muestras se vuelve a probar la principal), así que lo normal es una sola sonda; una ronda de respaldo añade una sonda más (como máximo tres).

**Nunca se inventa un valor** (RF-MON-05): una métrica que no se pudo leer en esta muestra es «no disponible» con la lista de fuentes probadas y el motivo de cada una (no existe, comando no instalado, falló con código N, salida no reconocida). Si la sonda entera falla (tiempo de espera de 10 s, canal rechazado), no se envía muestra: la interfaz atenúa la anterior y muestra su antigüedad. Sin sistema Linux (`uname -s` distinto) o sin shell POSIX, todo aparece como no disponible con ese motivo (RNF-44).

**Pausa:** el muestreo solo corre mientras la vista está visible: al salir de ella o al ocultarse la ventana la interfaz lo detiene, y bloquear la aplicación lo detiene siempre en el backend (comprobado contando los canales `exec` que registra el servidor: 0 en esos intervalos). Intervalo configurable de 2 a 60 s (5 por defecto). El monitor usa la sesión existente como un usuario más (ADR-34); las sesiones abiertas desde el monitor se comportan como las de *Conectar*.

**Parsers** estrictos y acotados (longitud de líneas y textos, 64 sistemas de archivos, se ocultan los sistemas de archivos virtuales y los montajes repetidos del mismo dispositivo), probados con *fuzzing* (30 min, 44,5 millones de ejecuciones sin fallos).

## ADR-41 · Historial de comandos aproximado y cifrado

**Decisión:** desactivado por defecto. Cuando se activa, cada terminal reconstruye las líneas a partir de lo tecleado y **solo las guarda si la pantalla las muestra** (eco). Así no se registran contraseñas ni nada escrito con el eco desactivado. Tampoco se registra nada dentro de programas a pantalla completa (pantalla alternativa: vim, htop, mc, less) ni las líneas que empiezan por espacio (como `HISTCONTROL=ignorespace`). Tras autocompletar con Tab o editar la línea, se toma el texto de la pantalla desde donde empieza lo tecleado. Una línea recuperada solo con las flechas no se registra, porque no se sabe dónde acaba el *prompt*. Cada línea se cifra con la DEK (XChaCha20-Poly1305, datos asociados ligados al identificador de la fila) dentro de la base ya cifrada. No tiene índice de texto: se busca en memoria tras descifrar. Al desactivarlo deja de registrar en el mismo instante (indicador atómico consultado en cada pulsación). Al bloquear no se registra nada. «Borrar historial de comandos» elimina todas las filas. Retención de 1 a 365 días (30 por defecto). Solo se exporta si se marca expresamente.

## ADR-42 · Búsqueda, limpieza, retención y exportación del historial

**Decisión:** índice FTS5 (`unicode61`, sin acentos) sobre servidor, acción y detalles, mantenido por *triggers* (migración v4). Cada palabra buscada se pone entre comillas y con prefijo, así que nada de lo escrito se interpreta como sintaxis FTS. Filtros por categoría, resultado, servidor (la etiqueta guardada con el evento, para que sigan visibles los de conexiones borradas) y fechas. Orden por cualquier columna y páginas de 100 que se cargan al desplazarse. Con 100 000 eventos, la consulta más lenta tarda unos 215 ms (límite: 300 ms).

**Limpieza:** se puede borrar todo, lo anterior a una fecha o lo de un servidor, y se borra también el historial de sesiones correspondiente. Siempre queda un evento «historial limpiado». La retención se aplica al desbloquear, al cambiar los ajustes y cada 6 horas.

**Exportación:** el diálogo de guardar lo abre el backend (la WebView no recibe permisos de archivos) y el archivo se escribe con permisos 0600. Formatos:
- **CSV:** cabecera fija y fechas ISO 8601 en UTC. Las celdas que una hoja de cálculo tomaría por fórmula (empiezan por `=`, `+`, `-` o `@`) se neutralizan.
- **JSON.**

Al exportar se vuelven a descartar las claves de detalle que pudieran llevar secretos. La variable `SSHM_E2E_EXPORT_DIR` sustituye el diálogo en las pruebas automáticas.

## ADR-43 · Memoria de WebKitGTK: sin composición acelerada y caché mínima

**Decisión:** al arrancar, `hardening.rs` fija `WEBKIT_DISABLE_COMPOSITING_MODE=1` salvo que el usuario ya haya dado un valor o pida aceleración con `SSHM_WEBKIT_ACCELERATION=1`. En `setup`, la WebView usa `HardwareAccelerationPolicy::Never` y `CacheModel::DocumentViewer` (crate `webkit2gtk =3.1.0`, la versión que ya trae wry). La interfaz no tiene animaciones ni contenido remoto que justifiquen la composición por GPU: así se ahorran unos 55 MiB de PSS en reposo (de 318 a 263 MiB en la medida de referencia) sin diferencia visible.

**Además:** las páginas se cargan bajo demanda (`React.lazy`), xterm.js solo se carga al abrir la primera terminal y los siete idiomas que no son el inglés se cargan al elegirlos. El JavaScript inicial bajó de 1033 KB a 565 KB.

**Límite conocido:** en reposo el total sigue por encima de los 180 MiB de RNF-12. Unos 75 MiB son el propio WebKitGTK y JavaScriptCore, y en el entorno de medida (Xvfb con llvmpipe) unos 52 MiB más son Mesa/LLVM. **Aprobado el 10-12-2026:** RNF-12 pasa a < 280 MiB de PSS (medido: 259 MiB).

## ADR-44 · Ajustes completos: Panel personalizable, notificaciones, copia de seguridad e idiomas bajo demanda

**Panel:** `dashboard.layout` guarda la lista ordenada de las nueve tarjetas con su visibilidad. El backend la normaliza (añade las tarjetas que falten al final y quita duplicadas o desconocidas) y rechaza una disposición que no esté normalizada, así una versión futura con tarjetas nuevas no rompe la guardada.

**Notificaciones** (plugin `notification`): solo para transferencias terminadas o fallidas y desconexiones no pedidas, cada una con su interruptor, y solo cuando la ventana no tiene el foco. El permiso del escritorio se pide al activar una de ellas, nunca al arrancar. El texto no incluye rutas ni nombres de archivo; solo el nombre de la conexión.

**Copia de seguridad:** el backend abre el diálogo de carpeta y crea dentro `workshell-backup-<marca>` (0700) con:
- `workshell.db`: copia hecha con `sqlcipher_export` hacia una base adjunta **con la misma clave** (nunca pasa por texto plano) y con `user_version` copiado para que las migraciones la reconozcan;
- `vault.json` (material de clave protegido por la contraseña maestra), `known_hosts` propio y `README.txt`, todos 0600.

Para restaurar basta con copiar esos archivos en una instalación cerrada; solo se abre con la contraseña maestra.

**Exportar conexiones:** JSON 0600 con conexiones y grupos, sin contraseñas, frases de paso, claves ni la ruta de nada que no sea la clave elegida por el usuario.

**Idiomas:** el inglés va en el paquete inicial; los otros siete se cargan con `import.meta.glob` al elegirlos. Una prueba exige las mismas claves y los mismos marcadores `{{…}}` que en inglés en los 8 idiomas. Las traducciones al catalán, gallego, euskera, francés, italiano y portugués europeo las hice yo y necesitan revisión nativa.

## ADR-45 · Accesibilidad AA comprobada en CI

**Decisión:** tres comprobaciones automáticas:
- `scripts/check-contrast.mjs` calcula el contraste de cada par de tokens de color en los dos temas: texto (4,5:1), texto de estado sobre su propio tinte (alertas), anillo de foco y bordes de controles de formulario (3:1, WCAG 1.4.11).
- `e2e/phase7.mjs` inyecta axe-core 4.14 en la WebView real y audita (etiquetas WCAG 2.0/2.1/2.2 A y AA) cada pantalla y los diálogos principales en los dos temas. Además recorre con Tab cada pantalla y exige un anillo de foco visible en cada parada.
- La misma prueba comprueba euskera y francés a 1024×640: ninguna página se desborda en horizontal y ningún texto queda recortado sin puntos suspensivos.

**Cambios que salieron de la auditoría:**
- Nuevo token `--c-control-border` para los bordes de campos y desplegables.
- Colores de estado del tema claro más oscuros (aviso, error, información y conectado) para llegar a 4,5:1 también sobre su tinte.
- La lista de conexiones pasa a ser una lista de botones (se puede seleccionar con teclado), y la estrella de favorito es un botón aparte.
- Las pestañas de terminal siguen el patrón ARIA:
  - las flechas mueven entre pestañas, Supr cierra y F2 renombra;
  - la X es solo para el ratón, y el atajo se anuncia con `aria-keyshortcuts`;
  - los botones de acción quedan fuera del `tablist`.
- xterm usa `minimumContrastRatio: 4.5`, que ajusta los colores del servidor que no se leerían sobre el fondo.
- La lista de archivos solo es `listbox` cuando tiene elementos, y el orden de columna se anuncia con texto oculto.
- Las zonas desplazables tienen foco y los enlaces dentro de texto van subrayados.
- Los campos de fecha muestran el foco.

## ADR-46 · Paquete completo y pruebas de distribución

**Paquete:** `scripts/package-extras.mjs` genera los archivos que Debian espera y el empaquetador de Tauri no pone:
- `copyright` en formato DEP-5 (GPL-3+ desde la 0.9.1, ADR-47);
- `THIRD-PARTY-LICENSES.gz` con cada componente y los textos de sus licencias. Los *crates* de dependencias de compilación que traen código C compilado dentro (`openssl-src`, `sqlcipher-src`) también se incluyen;
- registro de cambios desde `changelog.json`, página de manual y guías de usuario;
- dependencias `libc6 (>= glibc de la compilación)` y `libgcc-s1`.

Se pasan a Tauri con `--config` desde `scripts/build-deb.sh`, que además ejecuta `lintian` y `desktop-file-validate`. El `.desktop` muestra «WorkShell» una sola vez (sin la categoría `System`). Iconos de 16 a 512 px.

**Pruebas:** batería E2E también en Wayland (Weston sin pantalla con XWayland), sondas de seguridad desde la WebView y prueba de actualización, desinstalación y purga con datos reales.

**Seguridad:** tras 3 fallos de autenticación con un servidor en 5 minutos, el backend exige confirmación (`AUTH_RETRY_CONFIRM`). El recuento vive en memoria por conexión y se borra al conectar bien. Las notificaciones solo nombran el servidor.

**Base de datos:** migración v5 con un índice por duración en el historial. La única consulta que rondaba el límite de 300 ms con 100 000 eventos (ordenar por duración y saltar a una página profunda) baja a unos 35 ms. La búsqueda de texto evalúa FTS una sola vez por consulta.

## ADR-47 · Licencia, identidad del proyecto e idiomas completos (0.9.1)

**Licencia:** GPL-3.0-or-later. Se declara en:
- `LICENSE` (texto completo de la GPL v3);
- `Cargo.toml` (`license` y `authors` de todo el espacio de trabajo);
- `package.json`;
- `tauri.conf.json` (`license`, `licenseFile`, `copyright`);
- el `copyright` DEP-5 (`License: GPL-3+`, con referencia a `/usr/share/common-licenses/GPL-3`);
- la página de manual y Ayuda → Acerca de.

Las 524 dependencias tienen licencias permisivas o MPL-2.0, todas compatibles con la GPL v3. `sqlcipher-src` incluye código de dominio público y WTFPL.

**Mantenedor:** Sergio Alfaro Lorite. El campo `Maintainer` sale de `authors` de `src-tauri/Cargo.toml` y lleva el marcador `pending@invalid` (dominio reservado por la RFC 2606) hasta que se publique el correo real. Lintian lo marca como `bogus-mail-host`, y `scripts/build-deb.sh` suprime solo esa etiqueta.

**Identificador:** `com.sergioalfaro.sshmanager` (antes `dev.sshmanager.app`). No afecta a los datos del usuario: las rutas son `~/.local/share/ssh-manager` y similares, fijas, y la interfaz no usa el almacenamiento web, que es lo único que Tauri sitúa por identificador. Comprobado con `scripts/upgrade-test.sh` desde la 0.3.0 y desde la 0.9.0.

**AppStream:** `/usr/share/metainfo/com.sergioalfaro.sshmanager.metainfo.xml`, generado por `package-extras.mjs`, con la lista de versiones sacada del registro de cambios. Los metadatos van bajo CC0-1.0, que es la licencia habitual para estos archivos (decisión propuesta, revisable). La URL se añade sola cuando `repository` exista en `Cargo.toml`; mientras tanto, `appstreamcli` solo avisa de `url-homepage-missing`.

**Idiomas:** el menú lateral y los títulos de página en español estaban en inglés y ya están traducidos. Dos pruebas nuevas en `src/i18n/usage.test.ts` lo vigilan:
1. Cada `t("…")` literal del código debe existir en inglés y, por la prueba de paridad, en los 8 idiomas.
2. Un texto idéntico al inglés en otro idioma es un fallo, salvo que esté en `src/i18n/same-as-english.json`: nombres de producto, unidades, formatos y palabras que realmente coinciden, como «Terminal» o «Local». Una tercera prueba avisa si esa lista se queda vieja.

El `.desktop` lleva el comentario y las palabras clave en los 8 idiomas.

## ADR-48 · Port knocking por servidor (Fase 9, 0.10.0)

**Contexto:** algunos servidores mantienen el puerto SSH cerrado hasta recibir una secuencia de intentos de conexión. Hay que integrarlo sin cambiar en nada las conexiones que no lo usan y sin convertir la aplicación en una herramienta de escaneo.

**Decisión:**
- Configuración opcional por conexión (`Connection.portKnocking`, JSON en la columna `connections.port_knocking`, migración v6): activado, de 1 a 16 pasos `{puerto, tcp|udp}`, pausa entre llamadas (0–10 000 ms, 200 por defecto), espera del puerto SSH (500–60 000 ms, 3000), reintentos de la secuencia completa (0–10, 2) y pausa entre reintentos (0–60 000 ms, 2000). Validación en el backend; los errores llevan campo y motivo.
- Envío (`crates/sshm-ssh/src/knock.rs`): solo a la primera dirección resuelta del servidor y solo a los puertos configurados. TCP: intento de conexión con 250 ms de límite (rechazo o expiración cuentan como llamada hecha). UDP: datagrama vacío. Los errores locales (red caída, dirección no disponible, permiso denegado) cortan el intento.
- Tras la secuencia se abre la conexión TCP al puerto SSH dentro de la espera, **y ese mismo socket se entrega a russh**: no hay una segunda conexión que pueda llegar tarde. Si el puerto no abre, se repite la secuencia. Agotados los intentos, error `PORT_KNOCK_FAILED` y **no se intenta SSH**. La verificación de clave de host y la autenticación siguen después exactamente igual.
- Con servidor de salto la combinación se rechaza (`knockSteps`/`with_jump`): las llamadas saldrían de este equipo, no del salto. El salto puede tener su propio port knocking, que se aplica a su conexión directa.
- Nuevo paso de progreso `knock` (con «intento n de m») en la conexión y en la prueba de conexión. Prueba manual `knock_test`/`knock_test_cancel` desde el formulario: informa de «puerto abierto/cerrado» y no inicia sesión, porque un puerto abierto no demuestra que SSH funcione.
- Privacidad: la secuencia vive cifrada con la base de datos, no aparece en logs ni en el historial (eventos `port_knock_succeeded`/`failed`/`tested` con número de pasos, intentos, duración y origen, nunca puertos) y la exportación de conexiones solo conserva el indicador `enabled`.
- Cancelación: cada sesión en curso tiene un `CancellationToken`; cerrar una sesión que conecta corta también las llamadas. `session_for` cierra la sesión que abrió si su usuario se cancela o expira.

**Alternativas descartadas:** usar `knock` del sistema (dependencia externa y sin control de errores); llamar a todas las direcciones resueltas (multiplica el tráfico y no ayuda: el cortafuegos abre para un origen y destino); considerar éxito la secuencia sin comprobar el puerto (el requisito pide no suponerlo).

## ADR-49 · Operaciones masivas (Fase 9, 0.10.0)

**Contexto:** ejecutar un comando, enviar o descargar archivos en varios servidores. El riesgo principal es actuar sobre más servidores de los que el usuario cree, o creer que todo fue bien cuando un servidor falló.

**Decisión:**
- Sección propia («Operaciones masivas», `#/bulk`, Ctrl+7). Seleccionar no ejecuta nada. La selección combina grupos completos, servidores sueltos y exclusiones; el backend recibe siempre la **lista exacta** de conexiones (sin duplicados, máximo 500).
- Confirmación: diálogo con el comando exacto (o los elementos y destinos de cada servidor), avisos y lista de servidores. Si el comando parece destructivo o con privilegios (reglas compartidas en `src/shared/bulk/command-rules.json`, leídas por backend y frontend), o hay un servidor de grupo sensible o con usuario `root`, hay que **escribir el número de servidores**, y el backend lo vuelve a comprobar (`confirmCount`).
- Comandos: cada servidor usa su propia sesión (reutiliza una conectada o abre otra, con verificación de clave de host y autenticación normales), un canal `exec` aparte y el usuario de la conexión; nunca se añade `sudo`. Concurrencia 1–16 (4 por defecto) con un semáforo; límite de tiempo por servidor (600 s por defecto). Se guardan por separado stdout y stderr (máximo 256 KiB por flujo, indicando el corte), código de salida o señal, inicio y fin. **Completado solo con código 0**; el resultado nunca es global. Cancelar envía SIGTERM y cierra el canal; los servidores en cola no llegan a empezar. Al bloquear la aplicación se cancelan los comandos en curso.
- Reintento: nueva ejecución solo con los servidores fallidos o cancelados, que vuelve a pasar por la confirmación.
- Transferencias: cada servidor recibe transferencias normales de la cola (una por carpeta de origen), marcadas con `bulk_id`, con política de conflicto fija (omitir, sobrescribir, renombrar; nunca pregunta) y protocolo fijo sin cambio automático de SFTP a SCP. Las descargas van a `<carpeta>/<nombre seguro del servidor>/`, con sufijo `-2`, `-3` si dos nombres coinciden. Reintentar reutiliza `transfer_retry` para las fallidas y vuelve a encolar las que no llegaron a crearse.
- Datos: las ejecuciones viven solo en memoria (se pierden al cerrar). El historial de actividad guarda recuentos y códigos de salida, nunca el comando ni la salida. El texto del comando va al historial de comandos (cifrado) solo si está activado y no parece contener un secreto ni empieza por espacio.

**Límite conocido:** que el proceso remoto termine al cancelar depende del servidor. OpenSSH 9.x de las pruebas atiende la señal (comprobado); otros servidores pueden ignorarla.

## ADR-50 · Cambio de nombre a WorkShell sin pérdida de datos (0.11.0)

**Contexto:** el proyecto pasa a llamarse WorkShell. Las instalaciones de SSH Manager (≤ 0.10.0) tienen sus datos en `~/.local/share/ssh-manager` (bóveda, base cifrada `ssh-manager.db`, known_hosts propio, preferencias), `~/.local/state/ssh-manager` (registros) y `~/.cache/ssh-manager`. Nada de eso puede perderse, duplicarse ni sobrescribirse.

**Decisión:**
- **Nombres visibles:** WorkShell en la interfaz (8 idiomas), ventana, menú, manual, metadatos, documentación e icono nuevo. Paquete y binario `workshell`. Identificador `com.sergioalfaro.workshell` (provisional: el dueño no lo ha confirmado; se cambia en `tauri.conf.json` y el AppStream lo sigue).
- **Paquete:** `Conflicts: ssh-manager` y `Replaces: ssh-manager`. APT retira SSH Manager al instalar WorkShell: un solo binario y una sola entrada de menú. Ningún script del paquete toca datos del usuario.
- **Migración al arrancar** (`sshm-core/src/migration.rs`, antes de abrir nada):
  1. Si solo existe la carpeta antigua, se **renombra** (operación atómica del sistema de archivos) al nombre nuevo y se deja en el nombre antiguo un **enlace simbólico** relativo. No hay copia, así que no hay duplicados, y el enlace mantiene funcionando cualquier cosa que use la ruta antigua.
  2. Si el nombre antiguo ya es un enlace, la migración ya se hizo: no se hace nada.
  3. Si existen las dos carpetas, no se toca ninguna. WorkShell usa la suya y muestra la antigua en Ajustes → Datos.
  4. Si el renombrado falla (otro sistema de archivos, permisos), WorkShell usa la carpeta antigua tal como está.
  5. Dentro de la carpeta de datos, `ssh-manager.db` pasa a `workshell.db`: primero `-wal` y `-shm` (van ligados por nombre) y la base al final, de modo que una interrupción se completa en el siguiente arranque. Si `workshell.db` ya existe, la antigua no se toca. Mientras no exista `workshell.db`, la aplicación abre `ssh-manager.db` (nunca crea una base vacía al lado de los datos del usuario).
  6. Si un proceso `ssh-manager` del mismo usuario está en marcha, la migración se aplaza al siguiente arranque y se usan las carpetas antiguas tal cual.
- **Compatibilidad criptográfica:** la bóveda (`vault.json`) y la base no se reescriben; la misma contraseña maestra abre los mismos datos con la misma clave.
- **Copias de seguridad:** las nuevas contienen `workshell.db`. Las de SSH Manager (`ssh-manager.db`) se restauran igual: WorkShell renombra el archivo al arrancar si no hay `workshell.db`.
- **Se conservan a propósito** (no visibles para el usuario): crates `sshm-*`, variables `SSHM_*`, eventos `sshm://`, prefijos internos. Renombrarlos no aporta nada al usuario y añade riesgo.

**Vuelta atrás:** SSH Manager 0.10.0 sigue encontrando sus carpetas por el enlace, pero busca `ssh-manager.db`. Para volver, hay que cerrar WorkShell y renombrar `workshell.db` (y sus `-wal`/`-shm`) a `ssh-manager.db`. Se documenta en la guía de migración.

# Preguntas abiertas para tu revisión

| ID | Pregunta | Propuesta por defecto |
|----|----------|----------------------|
| **Q-01** | ¿Cifrar la base de datos completa con SQLCipher? | **Respondida: sí** (ADR-08) |
| **Q-02** | ¿Clave de recuperación opcional generada y guardada por el usuario? | No en v1; candidata para v1.x |
| **Q-03** | Al bloquear la app, ¿mantener o cerrar las sesiones SSH activas por defecto? | **Respondida: mantener** (ADR-19) |
| **Q-04** | Al aceptar un host, ¿escribir por defecto solo en el known_hosts propio? | Sí, con casilla para añadir también a `~/.ssh/known_hosts` |
| **Q-05** | ¿Cian como color de estado «conectado/completado»? | **Respondida: sí** (ADR-24) |
| **Q-06** | ¿Aceptas los ajustes de navegación (grupos integrados en Connections, Help/About al pie)? | Sí, manteniendo el acceso «Groups» |
| **Q-07** | Licencia, nombre y correo del mantenedor, identificador de aplicación y URL del repositorio | **Parcialmente resuelta (10-12-2026):** licencia GPL-3.0-or-later, mantenedor Sergio Alfaro Lorite, identificador `com.sergioalfaro.sshmanager` (ADR-47). URL del repositorio `https://github.com/SergiioAlfaro/WorkShell` (10-12-2026; el identificador pasó a `com.sergioalfaro.workshell` con Q-09). **Pendiente:** correo del mantenedor (marcador `pending@invalid`). Sin ellos no se publica la 1.0.0 |
| **Q-09** | Identificador de aplicación de WorkShell | **Pendiente:** se usa `com.sergioalfaro.workshell` (mismo espacio de nombres ya confirmado). `com.workshell.app` solo si el dominio `workshell.app` es del proyecto (ADR-50) |
| **Q-08** | Hardware de referencia para medidas y calibración | 4 núcleos, 8 GB RAM, SSD |
| **Q-09** | ¿Aceptas desactivar `freezePrototype` para poder usar xterm.js (ADR-32)? | **Respondida: sí** (9-12-2026) |
| **Q-09** | Dónde se publicarán los `.deb` y cómo se firmarán | A decidir en la Fase 8 |
| **Q-10** | Versiones de Ubuntu soportadas | 24.04 LTS y 26.04 LTS; 22.04 sin soporte probado |
| **Q-11** | Protocolo por defecto SFTP y SCP como opción de compatibilidad | Sí |
| **Q-12** | ¿Mantener el historial de comandos en la v1 dada su naturaleza aproximada? | Sí, desactivado por defecto |

# Recomendación técnica final

Construir WorkShell como **un único proceso Tauri 2 con un backend Rust modular y russh como motor SSH único**, con xterm.js para la terminal, SFTP como protocolo principal y SCP propio como compatibilidad, SQLite con secretos cifrados por envoltura (Argon2id + XChaCha20-Poly1305) y verificación de host estricta sin atajos.

Las dos condiciones para que esta recomendación sea sólida son:
1. **Superar el spike de russh** al inicio de la Fase 3 (es la decisión de más riesgo y la única con alternativa documentada).
2. **Montar desde la Fase 2** los servidores de prueba en contenedores y el empaquetado en CI, para que cada fase se valide contra OpenSSH real y en las distribuciones objetivo.
