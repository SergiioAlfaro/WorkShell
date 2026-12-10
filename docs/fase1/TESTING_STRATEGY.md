# TESTING_STRATEGY — Estrategia de pruebas

## 1. Principios

- **Sin servidores externos.** Todo se prueba contra servidores SSH creados en el propio equipo o en CI.
- **Pruebas con servidores reales de OpenSSH**, no solo simulaciones, porque el objetivo es funcionar con servidores reales.
- **Lo crítico se prueba primero y más:** vault, verificación de host, protocolo SCP, integridad de transferencias.
- **Cada error corregido deja una prueba de regresión.**

## 2. Pirámide de pruebas

```mermaid
flowchart TB
    E2E["E2E de la aplicación<br/>tauri-driver + WebdriverIO<br/>(decenas)"]
    INT["Integración backend<br/>servidor russh en proceso + contenedores OpenSSH<br/>(cientos)"]
    FE["Componentes frontend<br/>Vitest + Testing Library<br/>(cientos)"]
    UNIT["Unitarias Rust<br/>cripto, parsers, cola, validaciones<br/>(cientos-miles)"]
    E2E --> INT --> UNIT
    E2E --> FE
```

## 3. Niveles

### 3.1 Unitarias (Rust)

| Área | Qué se prueba |
|------|---------------|
| Vault | Vectores oficiales de Argon2id (RFC 9106) y XChaCha20-Poly1305; ida y vuelta; manipulación de texto cifrado, nonce y AAD → error; cambio de contraseña; contraseña incorrecta |
| Verificador | Comparación en tiempo constante (revisión de código + prueba funcional) |
| known_hosts | Parser: entradas simples, con puerto `[host]:puerto`, nombres cifrados, comodines, `@revoked`, `@cert-authority`, líneas malformadas |
| Importación de config | `Host`, comodines, `Include`, `Match`, `ProxyJump`, directivas desconocidas |
| Cliente SCP | Máquina de estados contra flujos simulados: respuestas correctas, errores del servidor, nombres maliciosos, tamaños inconsistentes, truncados |
| Monitor | Parsers de `/proc/stat`, `/proc/meminfo`, `df -P`, `os-release` con muestras reales de varias distribuciones y entradas corruptas |
| Cola de transferencias | Concurrencia, cancelación, reintentos con espera, transición a «interrumpida» |
| Validaciones | Host, puerto, rutas, nombres de grupo |
| Errores | Correspondencia código ↔ categoría; ningún `AppError` serializa información sensible |

**Pruebas basadas en propiedades** (proptest) para parsers y para «cifrar → descifrar = identidad».

**Fuzzing** (cargo-fuzz) de: parser SCP, parsers del monitor, parser de known_hosts, parser de `~/.ssh/config`. Ejecución corta en cada CI y larga (≥ 1 h) antes de cerrar las fases 5b y 6.

### 3.2 Integración del backend

**a) Servidor SSH en proceso (sin Docker).** russh incluye un servidor; se usa para pruebas rápidas y deterministas que corren en cualquier máquina:
- Autenticación por contraseña, clave, teclado interactivo.
- Host desconocido / conocido / cambiado.
- Canales PTY (eco), exec, subsistema SFTP (servidor russh-sftp).
- **Servidor malicioso** controlado: banners largos, salidas infinitas, respuestas SCP manipuladas, desconexiones a mitad.

**b) Servidores OpenSSH reales en contenedores** (Docker o Podman, solo en local/CI):

| Contenedor | Propósito |
|------------|-----------|
| `debian13-ssh` | Referencia: OpenSSH de Debian 13, SFTP y SCP, usuarios con contraseña y con clave |
| `ubuntu2404-ssh` | Variación de versión de OpenSSH |
| `sftp-off` | Subsistema SFTP desactivado (modo solo SCP) |
| `scp-off` | Sin binario `scp` en el servidor |
| `bastion` + `internal` | ProxyJump; `internal` solo alcanzable desde el bastión |
| `legacy` | Solo algoritmos antiguos (verifica que se rechazan por defecto y que funciona la opción heredada) |
| `alpine-busybox` | Monitor con herramientas reducidas |
| `dropbear` | Servidor alternativo, funcionalidad reducida documentada |

- Las imágenes se construyen desde Dockerfiles del repositorio (sin imágenes de terceros sin revisar).
- Las claves de host se generan al construir, y una tarea permite regenerarlas para simular un cambio de identidad.
- Red de contenedores interna; sin exposición a la red exterior.
- Un agente SSH de prueba (`ssh-agent` aislado con un socket temporal) para la autenticación por agente.

Si Docker no está disponible, las pruebas de (b) se marcan como omitidas con aviso claro, y las de (a) siguen ejecutándose.

### 3.3 Frontend

- **Vitest + Testing Library:** componentes, formularios, validaciones, estados vacíos, diálogos de confirmación (el botón destructivo no tiene el foco).
- El cliente IPC se sustituye por un simulador tipado generado a partir de los mismos tipos que el backend.
- **i18n:** prueba que todas las claves existen en todos los idiomas; linter que prohíbe literales en JSX.
- **Accesibilidad:** axe en las pruebas de componentes.

### 3.4 End-to-end

- **tauri-driver + WebdriverIO** sobre WebKitWebDriver (paquete `webkitgtk-webdriver` de Debian), en Xvfb en CI.
- Escenarios principales:
  1. Primer inicio → crear contraseña → bloquear → desbloquear.
  2. Crear conexión → host desconocido → aceptar → terminal → `hostname` correcto.
  3. Clave de host cambiada → bloqueo sin opción de continuar.
  4. Subir y descargar carpeta, conflicto, cancelar.
  5. Monitor con métricas y métrica no disponible.
  6. Historial: filtrar, exportar, limpiar.
  7. Cambio de idioma y tema.
- Escenario anti-confusión: 3 terminales a 3 contenedores; acciones en cada pestaña verifican el `hostname` correcto (RNF-21).

### 3.5 Seguridad

| Prueba | Frecuencia |
|--------|-----------|
| Secretos marcados: buscar el marcador en logs, base de datos (bytes), exportaciones, salida de la consola | Cada CI |
| Todos los comandos protegidos devuelven `VAULT_LOCKED` estando bloqueada | Cada CI |
| Revisión de capacidades Tauri y CSP (prueba que falla si se añade un plugin o permiso no listado) | Cada CI |
| `cargo audit`, `cargo deny`, `npm audit` | Cada CI y semanalmente |
| Permisos de archivos creados (0600/0700) | Cada CI |
| Revisión manual guiada por `SECURITY.md` | Cierre de fases 2, 3, 5b y 8 |

### 3.6 Rendimiento

| Medida | Método | Objetivo |
|--------|--------|----------|
| Arranque | Tiempo hasta la pantalla de desbloqueo | < 2 s |
| Memoria | RSS de todos los procesos de la app en escenarios definidos | RNF-12, RNF-13 |
| Terminal | `cat` de 50 MB; latencia del bucle de eventos medida en el frontend | Pausas < 100 ms |
| SFTP | Archivo de 1 GiB contra contenedor en local, comparado con `sftp` de OpenSSH | ≥ 70 % |
| Historial | Consultas sobre 100 000 eventos | < 300 ms |

Las mediciones se guardan por versión para detectar regresiones.

### 3.7 Compatibilidad y paquete

- Instalación del `.deb` en contenedores limpios Debian 13, Ubuntu 24.04 y 26.04 en cada CI (arranque hasta la bienvenida con Xvfb).
- Máquinas virtuales limpias antes de la versión: GNOME (Wayland y X11), KDE Plasma, Xfce.
- `lintian` sobre el paquete.

### 3.8 Monitor e historial (Fase 6)

- Servidores de prueba adicionales: `busybox` (puerto 2206, utilidades BusyBox y ash; sustituye a Alpine, cuya imagen no está disponible en el entorno de pruebas) y `monitor-lab` (2207, al que las pruebas pueden quitar herramientas u ocultar archivos de `/proc`).
- Precisión: `sshm-monitor/tests/servers.rs` compara CPU (±5 puntos), memoria (±1 %), disco y tiempo encendido con las lecturas del propio sistema.
- Pausa: los servidores registran cada petición `exec` (`LogLevel DEBUG1`); `scripts/e2e-monitor-prepare.sh count` comprueba que hay 0 mientras la vista está oculta o la aplicación bloqueada.
- Historial: 100 000 eventos, cada búsqueda y filtro < 300 ms (`history_of_100k_events_is_searched_under_300_ms`).

### 3.9 Accesibilidad, idiomas y ajustes (Fase 7)

- `npm run contrast`: contraste de los tokens de color de los dos temas (texto 4,5:1; foco y bordes de controles 3:1; texto de estado sobre su tinte).
- `e2e/phase7.mjs` (87 comprobaciones):
  - axe-core sobre todas las pantallas y los diálogos principales en los dos temas;
  - recorrido con Tab con anillo de foco visible en cada parada;
  - preferencias de terminal aplicadas a xterm al momento;
  - atajos F1 y Ctrl+,;
  - el Panel y los ajustes se conservan tras reiniciar;
  - copia de seguridad cifrada y exportación sin secretos;
  - euskera y francés a 1024×640 sin desbordes ni textos cortados.
- Prueba de idiomas (`i18n.test.ts`): los 8 idiomas con las mismas claves que el inglés y ninguna vacía; `scripts/gen-licenses.mjs` regenera la lista de licencias y CI exige que esté al día.
- Prueba de usabilidad manual con 2 principiantes: `docs/fase7/PRUEBA_USABILIDAD.md`.

### 3.10 Distribución y seguridad (Fase 8)

- **Wayland:** `scripts/wayland-run.sh` lanza un Weston sin pantalla con XWayland, como GNOME y KDE. La ventana es cliente Wayland (`GDK_BACKEND=wayland`) y X11 solo sirve de respaldo del portapapeles. La batería completa pasa también así (Fase 8: 251 comprobaciones). El recorrido con Tab se omite, porque un compositor sin pantalla no da foco de teclado a la ventana.
- `e2e/security.mjs` (21 sondas desde la WebView): ACL de capacidades, CSP, secretos que no salen del backend y `VAULT_LOCKED` con la aplicación bloqueada.
- `scripts/upgrade-test.sh` + `e2e/upgrade.mjs`: actualizar desde una versión anterior, desinstalar, reinstalar y purgar conservan los datos del usuario (con permisos 0600), y la contraseña guardada sigue funcionando.
- `scripts/build-deb.sh`: paquete con copyright, registro de cambios, manual, licencias y guías; falla con errores de lintian o de `desktop-file-validate`.
- Debian 13 y Ubuntu 26.04: trabajo `install-test` de CI. La batería E2E en esas distribuciones queda para máquinas virtuales (`docs/VALIDACION_EXTERNA.md`).
- **Idiomas (0.9.1):** `src/i18n/usage.test.ts` comprueba dos cosas:
  - cada clave literal usada con `t()` existe;
  - ningún texto queda igual que en inglés salvo los de `same-as-english.json`.

  `e2e/phase7.mjs` revisa también el español a 1024×640.
- **Contraseña maestra:** `tests_phase8::master_password_change_keeps_every_credential`.

### 3.11 Port knocking y operaciones masivas (Fase 9)

- **Servidor knockd:** servicio `knock` de `test/ssh-servers` (knockd + iptables con `NET_ADMIN`). El puerto 22 está cerrado hasta recibir TCP 7000, UDP 8000, TCP 9000 desde la misma dirección; la regla se borra a los 30 s. Las pruebas lo alcanzan por su dirección del puente Docker local (`docker inspect`), nunca por un puerto publicado: el proxy de Docker aceptaría cualquier conexión y ocultaría el cortafuegos. **Nunca se envían llamadas a servidores externos**: el resto de pruebas usa 127.0.0.1.
- **Unitarias:** `knock.rs` (secuencias TCP/UDP con escuchas locales, reintentos, expiración, cancelación), validación del modelo, reglas de comandos compartidas (`command-rules.json`, mismos casos en Rust y en TypeScript), decodificación UTF-8 por trozos, nombres de carpeta seguros, agrupación de orígenes, confirmación tecleada.
- **Integración (`tests_phase9.rs`):** configuración y exportación, servidores sin port knocking, prueba manual (abierto, cerrado con reintentos, cancelado), validación de comandos masivos, errores por servidor, secretos fuera del historial y del disco, cancelación sin sesiones huérfanas; con `SSHM_TEST_SSH=1`: conexión real con port knocking, secuencia incorrecta con reintentos y sin intento SSH, comandos en 3–5 servidores (stdout/stderr, códigos, servidor caído), concurrencia máxima, cancelación (procesos remotos terminados), límite de tiempo, salida truncada, envío SFTP/SCP, destino por servidor, conflictos, SFTP forzado sin SFTP, descarga a carpetas separadas y reintento.
- **Frontend:** `src/features/bulk/bulk.test.ts` (selección, estados, carpetas, salida en vivo, reintento).
- **E2E (`e2e/phase9.mjs`, en español):** pestaña de port knocking, prueba manual y conexión real; selección, confirmación tecleada, resultados, cancelación, envío y descarga comprobados descargando de vuelta; axe en las pantallas nuevas; sin comando ni secretos en los logs. Genera las capturas de la documentación PDF.

## 4. Integración continua

```mermaid
flowchart LR
    A[Push / PR] --> B[Lint + formato<br/>clippy · rustfmt · eslint · tsc]
    B --> C[Unitarias Rust + frontend]
    C --> D[Integración: servidor en proceso]
    D --> E[Integración: contenedores OpenSSH]
    E --> F[Auditoría dependencias]
    F --> G[Build .deb en Debian 12]
    G --> H[Instalación en Debian 13 / Ubuntu + E2E]
```

La plataforma de CI (GitHub Actions u otra) se decidirá en la Fase 2 junto con el repositorio.

## 5. Datos de prueba

- Claves de prueba generadas en el arranque de la batería; ninguna clave real en el repositorio.
- Árboles de archivos generados con nombres difíciles (espacios, Unicode, comillas, saltos de línea, nombres muy largos) y tamaños límite (0 B, 1 B, 2 GiB+1).
- Archivos de `~/.ssh/config` y `known_hosts` de ejemplo con casos límite.

## 6. Hardware de referencia

Se propone fijar un equipo de referencia modesto (p. ej. 4 núcleos, 8 GB de RAM, SSD) para las medidas de rendimiento y la calibración de Argon2id. Pendiente de confirmar (Q-08).
