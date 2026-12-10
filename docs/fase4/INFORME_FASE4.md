# Informe de la Fase 4: Terminal SSH

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 9 de diciembre de 2026 · Versión: 0.4.0 · Estado: **aprobada el 9-12-2026 (Q-09: sí).**

## 1. Qué se ha construido

| Área | Resultado |
|------|-----------|
| Canal de shell (`sshm-ssh::shell`) | PTY remota con `TERM=xterm-256color`, modos de terminal UTF-8 (`IUTF8`, retroceso = DEL), variables `LANG`/`LC_*` del equipo (como `SendEnv` de Debian) y `COLORTERM=truecolor`; lectura y escritura por separado; cambio de tamaño (`window-change`); estado de salida y señal |
| Servicio de terminales | Varias shells por sesión SSH (multiplexación), búfer circular de 2 MiB por terminal, envío binario a la WebView con control de flujo por créditos (ADR-31), tarea de escritura separada para que un servidor que no lee la entrada no bloquee la salida |
| Ciclo de vida | Abrir sobre una sesión conectada o abrir una nueva que se cierra con su última terminal; estado *ejecutándose / terminada (con código) / desconectada*; reconexión manual en la misma pestaña conservando el contenido |
| Bloqueo | Al bloquear se dejan de enviar datos a la interfaz y se destruyen las terminales de la pantalla; las shells siguen vivas (Q-03) y al desbloquear se restauran las pestañas y su contenido desde el búfer |
| Interfaz | Página *Terminal* con pestañas (franja con el color del grupo, estado, renombrar con doble clic, reordenar arrastrando, cerrar con clic central), cabecera con el servidor siempre visible y etiqueta **SENSIBLE** en grupos sensibles, tiempo conectado, barra «Desconectado / Reconectar», búsqueda, menú contextual |
| xterm.js 6 | Complementos de ajuste, búsqueda, enlaces y Unicode 11. Sin complemento de portapapeles (OSC 52 no puede escribir el portapapeles); el título de ventana enviado por el servidor se ignora |
| Portapapeles y enlaces | Ctrl+Shift+C / Ctrl+Shift+V y menú, mediante comandos propios que solo funcionan desbloqueada (ADR-33). Pegado con saltos de línea → confirmación que muestra el texto, el número de líneas y el servidor de destino con su grupo. Enlaces http/https solo tras confirmar y validados en el backend |
| Atajos | Ctrl+C, Ctrl+D, Ctrl+Z, Ctrl+L, Ctrl+B, Ctrl+K y Ctrl+N van al servidor. La aplicación usa Ctrl+Shift+T/W/F/C/V, Ctrl+Tab y Ctrl+RePág/AvPág; para bloquear desde una terminal: **Ctrl+Shift+L** |
| Conexiones y Dashboard | Nuevo botón principal **Abrir terminal** (también doble clic en la lista y botón en favoritos); *Conectar* se mantiene para abrir solo la sesión |
| Servidores de prueba | Añadidos vim, nano, htop, less, tmux y mc; cada contenedor tiene su propio nombre de máquina y marcador `/etc/sshm-test-name` |

## 2. Criterios de aceptación

| # | Criterio | Estado | Evidencia |
|---|----------|--------|-----------|
| 1 | vim, nano, htop, less, tmux y mc, con teclas de función, ratón y pantalla alternativa | ✅ | E2E paso 4: pantalla alternativa en vim, htop, less, tmux y mc; ratón activo en vim (`mouse=a`) y mc; F10 cierra htop y mc; Ctrl+O/Ctrl+X en nano; Ctrl+B % divide tmux (capturas 03 y 04) |
| 2 | Colores 16/256/truecolor y Unicode (emoji y CJK de doble ancho) | ✅ | E2E paso 2: clases de color 16 y 256, color RGB exacto, negrita y subrayado; `漢字🚀` deja el cursor en la columna 6 (doble ancho) (captura 02). Prueba Rust de ida y vuelta UTF-8 por la PTY |
| 3 | Redimensionar actualiza `stty size` | ✅ | E2E paso 5 (reducir y ampliar la ventana), prueba Rust `shell_pty_size_resize_unicode_and_exit` |
| 4 | `cat` de 50 MB sin pausas > 100 ms; la memoria vuelve a niveles normales | ✅ con poco margen | Tres ejecuciones: 3,9–4,5 s (≈ 12 MB/s), pausa máxima entre fotogramas de **66, 90 y 82 ms**; memoria +21 a +47 MiB a los 8 s, frente a +53 a +73 MiB en el pico. Ver §5 |
| 5 | 10 pestañas sobre 3 servidores, cada una en el suyo | ✅ | E2E paso 9: cada pestaña responde con el nombre de su servidor, que coincide con su cabecera; las 10 comparten 3 conexiones SSH (captura 06). Prueba Rust equivalente |
| 6 | Pegado multilínea pide confirmación mostrando el servidor | ✅ | E2E paso 7: una línea se pega directamente; varias líneas abren el diálogo con el servidor y la etiqueta SENSIBLE; *Cancelar* no envía nada (captura 05) |
| 7 | Ctrl+C, Ctrl+D, Ctrl+Z y Ctrl+L llegan al servidor | ✅ | E2E paso 3 (`rc=130`, `Stopped`, salida de una shell anidada, pantalla limpia sin bloquear la app). Prueba Rust de Ctrl+C |
| 8 | OSC 52 no modifica el portapapeles local | ✅ | E2E paso 6: el servidor envía OSC 52 y el portapapeles conserva su valor |
| 9 | Bloquear oculta las terminales; al desbloquear se recuperan | ✅ | E2E paso 10: sin ningún elemento de terminal ni texto en pantalla estando bloqueada; tras desbloquear vuelven las 10 pestañas, el contenido anterior y la shell responde (captura 07). Prueba Rust `ssh_terminal_stream_flow_control_lock_replay_and_exit` |

Comprobaciones generales:

- clippy, ESLint y `tsc` estricto, sin avisos.
- 139 pruebas Rust (3 ignoradas por lentas) y 21 de interfaz.
- E2E: smoke, conexiones (19 comprobaciones) y terminal (67 comprobaciones).
- `cargo deny` y `npm audit` limpios.
- Paquete 0.4.0 instalado, arrancado y desinstalado en Ubuntu 24.04 limpio.

Los 38 comandos protegidos responden `VAULT_LOCKED` mientras la aplicación está bloqueada.

## 3. Errores encontrados y corregidos durante la fase

| Error | Cómo se encontró | Corrección |
|-------|------------------|-----------|
| La interfaz no arrancaba: xterm.js asigna `toString` a objetos propios y Tauri tenía los prototipos congelados | E2E (pantalla en blanco) | `freezePrototype` desactivado (**ADR-32, Q-09**) |
| Cerrar una sesión no cortaba la conexión si había terminales abiertas (cada una tenía una referencia) | Diseño de pruebas | La sesión se desconecta explícitamente; sus terminales pasan a «Desconectado» |
| El orden de las teclas podía alterarse (dos llamadas IPC simultáneas pueden terminar en otro orden) | Revisión | Una sola llamada en curso por terminal; lo tecleado mientras tanto se agrupa en la siguiente |
| Pegar con el botón central o el menú del sistema se saltaba la confirmación | Revisión | Todo pegado pasa por el mismo control |
| Franja negra bajo la última fila y huecos en las líneas de mc/tmux | Capturas | Fondo del área de la terminal y altura de línea 1 |
| Con muchas pestañas, las de la derecha quedaban fuera de la vista | E2E | Barra desplazable y la pestaña activa siempre visible |

## 4. Decisiones nuevas

- **ADR-31** Búfer circular de 2 MiB por terminal y control de flujo por créditos (512 KiB en vuelo, lotes ≤ 64 KiB).
- **ADR-32** `freezePrototype` desactivado por incompatibilidad con xterm.js. **Necesita tu visto bueno (Q-09).**
- **ADR-33** Portapapeles y enlaces solo a través de comandos propios protegidos por el bloqueo; la WebView no recibe permisos de esos plugins.
- Bloqueo desde una terminal con **Ctrl+Shift+L**, porque Ctrl+L pertenece al servidor. Fuera de la terminal, Ctrl+L sigue bloqueando.
- `COLORTERM=truecolor` se envía, pero solo llega si el servidor lo acepta (`AcceptEnv`). Las aplicaciones habituales detectan el color real igualmente.
- bash usa pegado entre corchetes: las líneas pegadas esperan en el prompt hasta pulsar Intro. Es una protección adicional del servidor que se conserva.
- Los nombres de pestaña sobreviven al bloqueo (se guardan en el backend); el orden manual de las pestañas no, porque se restauran por orden de apertura.

## 5. Limitaciones y pendientes

| Tema | Detalle |
|------|---------|
| Margen del criterio 4 | Medido en Xvfb con renderizado por software: pausa máxima de 66–90 ms frente al límite de 100 ms. En un escritorio con GPU debería haber más margen. Conviene repetir la medida en tu equipo de referencia (Q-08) |
| Memoria | 424 MiB PSS con una terminal en Xvfb (Fase 3: 334 MiB). El objetivo RNF-13 (< 350 MB con 5 terminales y una transferencia) **no se cumple aún** en este entorno; se trabajará en la Fase 7 (renderizado, tamaño del historial, procesos de WebKit) |
| Historial de la terminal | 5000 líneas fijas; configurable en la Fase 7 (RF-TERM-09), junto con fuente, tamaño y tema |
| Menú contextual | «Archivos de este servidor» aparece desactivado hasta la Fase 5 |
| Debian 13 | Sigue sin poder probarse aquí; los contenedores usan Ubuntu 24.04 |
| Pendiente de ti | Validar la fase, **Q-09**, Debian 13, Q-07 y Q-08 |

## 6. Cómo reproducir

```
scripts/test-servers.sh up          # reconstruye los contenedores con las nuevas herramientas
SSHM_TEST_SSH=1 cargo test --workspace
npx tauri build --no-bundle
xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/terminal.mjs
```

## 7. Capturas

`capturas/`:

1. Terminal con la cabecera del servidor sensible.
2. Colores y Unicode.
3. htop.
4. mc.
5. Confirmación de pegado.
6. Diez pestañas.
7. Aplicación bloqueada.
8. Pestaña reconectada.
