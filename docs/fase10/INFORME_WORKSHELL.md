# Informe: cambio de identidad de SSH Manager a WorkShell (0.11.0)

Fecha: 10 de diciembre de 2026. Decisión técnica: ADR-50. Procedimiento para el usuario: [`MIGRACION_WORKSHELL.md`](MIGRACION_WORKSHELL.md).

**Estado:** cambio completado y probado. No se ha añadido ninguna función ni se ha cambiado el funcionamiento. No se ha publicado ninguna versión ni creado ningún lanzamiento.

## 1. Decisiones

| Tema | Decisión | Origen |
|---|---|---|
| Datos del usuario | Renombrado atómico de las carpetas `ssh-manager` a `workshell` (datos, estado y caché), con un enlace simbólico en el nombre antiguo | Elegido por el responsable |
| Archivo de la base | `ssh-manager.db` pasa a `workshell.db` (antes, sus archivos `-wal` y `-shm`) | Elegido por el responsable |
| Nombres internos (`sshm-*`, `SSHM_*`, `sshm://`) | Se conservan | Elegido por el responsable |
| Identificador | `com.sergioalfaro.workshell`, **provisional**: la pregunta quedó sin respuesta (Q-09). `com.workshell.app` implicaría un dominio no confirmado | Pendiente |
| Paquete y binario | `workshell`, con `Conflicts: ssh-manager` y `Replaces: ssh-manager` | Propuesta |
| Versión | 0.11.0 | Propuesta |

## 2. Cambios realizados

**Identidad visible:**

- Ventana, menú lateral, bienvenida, bloqueo, Ayuda, ajustes, errores y diálogos: «WorkShell» en los 8 idiomas. En euskera se ajustaron las declinaciones: *WorkShellek*, *WorkShellen*.
- Icono nuevo: una «W» trazada como en una línea de órdenes, seguida de un cursor cian, sobre el mismo fondo morado degradado.
  - Fuente: `assets/icon.svg`.
  - PNG de 16 a 512 px, legible a 16 px y en temas claro y oscuro.
  - El componente `Logo.tsx` usa el mismo dibujo.
- `.desktop`:
  - nombre WorkShell, descripción «Advanced SSH Server Management Platform» en 8 idiomas;
  - categorías `Network;RemoteAccess;`, una sola principal para no aparecer dos veces en el menú;
  - la palabra clave «ssh manager» para que quien busque el nombre antiguo lo encuentre;
  - `StartupWMClass=workshell`. Se comprobó con xprop que la ventana tiene `WM_CLASS` `workshell`/`Workshell` y título «WorkShell».
- Paquete y metadatos:
  - paquete `workshell`, `/usr/bin/workshell`, `/usr/share/doc/workshell/`, manual `workshell(1)` con una sección de migración;
  - AppStream `com.sergioalfaro.workshell` con `<replaces>` del identificador anterior;
  - copyright DEP-5, registro de cambios con la entrada 0.11.0, licencias de terceros.
- Archivos que crea la aplicación:
  - registros `workshell.*.log`;
  - copias de seguridad `workshell-backup-*` con `workshell.db`;
  - exportaciones `workshell-history-*` y `workshell-connections-*` (formato `workshell-connections`).
- Lista de contraseñas maestras prohibidas: se añadieron «workshell» y «work-shell».

**Migración** (`crates/sshm-core/src/migration.rs` y `paths.rs`; se ejecuta en `lib.rs::run` antes de abrir nada):

- casos de la tabla de la guía: mover y enlazar, ya migrado, las dos carpetas existen, fallo de renombrado, base con `-wal`/`-shm`, base nueva ya existente, interrupción a mitad;
- **aplazamiento si `ssh-manager` está en ejecución**;
- `database_file()` abre `ssh-manager.db` mientras no exista `workshell.db`, para no crear nunca una base vacía junto a los datos del usuario;
- Ajustes → Datos muestra los datos heredados y los datos de SSH Manager que se dejaron sin tocar (8 idiomas).

**Scripts y CI:**

- `build-deb.sh`, `package-extras.mjs`, `install-test.sh`, `gen-licenses.mjs`, `measure-memory.sh` y `ci.yml`;
- las E2E apuntan a `target/release/workshell`;
- `upgrade-test.sh` y `e2e/upgrade.mjs`, reescritos para comprobar el paso entre paquetes distintos:
  - el paquete antiguo queda retirado y hay una sola entrada de menú;
  - las carpetas se mueven con enlaces y queda una sola base;
  - se conservan la bóveda, las preferencias, los ajustes, el historial, el port knocking y la contraseña guardada.

**Documentación:**

- `README.md`;
- `docs/fase1/*`: ADR-50 y Q-09; tabla de transición en PACKAGING;
- guías de usuario en inglés y español, con el apartado «Venir de SSH Manager»;
- `VALIDACION_EXTERNA.md`, `docs/release/*`, `PRUEBA_USABILIDAD.md`, `PLAN_ROTACION_CLAVE.md`;
- `docs/WorkShell_Documentation_ES.md` y `.pdf` (sustituyen a los de SSH Manager): portada, encabezados, pies, apartado 8.1, 33.1 y capturas nuevas;
- `docs/fase10/MIGRACION_WORKSHELL.md` y este informe;
- los informes de las fases 2 a 9 llevan una nota histórica al principio.

**Código:**

- crate de la aplicación `workshell` y biblioteca `workshell_lib`;
- `index.html`, `package.json`;
- `tauri.conf.json`: `productName`, `mainBinaryName`, `identifier`, título, descripciones, plantilla y `conflicts`/`replaces`.

## 3. Referencias antiguas: clasificación

Las búsquedas cubrieron `SSH Manager`, `ssh-manager`, `ssh_manager`, `sshmanager`, los identificadores y las rutas. Antes del cambio había 303 menciones de «SSH Manager» en 108 archivos y 221 de «ssh-manager» en 52 archivos.

**1. Sustituidas:** todas las de la interfaz, los metadatos, el empaquetado, los scripts, la CI, las pruebas E2E, el código y la documentación vigente.

**2. Conservadas por compatibilidad o para la migración:**

| Dónde | Por qué |
|---|---|
| `migration.rs`, `paths.rs` (`LEGACY_DIR`, `LEGACY_DB`, `LEGACY_PROCESS`) | Encontrar y migrar los datos de SSH Manager y detectar si está en marcha |
| `tauri.conf.json` (`conflicts`/`replaces: ssh-manager`), AppStream `<replaces>` | Retirar el paquete antiguo; una sola entrada en el menú |
| Enlaces `~/.local/share/ssh-manager` (y `state`, `cache`) creados al migrar | Que las rutas antiguas sigan funcionando y no haya duplicados |
| `policy.rs`: «sshmanager», «ssh-manager» | Siguen siendo contraseñas maestras débiles |
| `.desktop`: palabra clave «ssh manager» | Encontrar la aplicación por su nombre anterior |
| Textos de Ajustes → Datos, README del paquete de copia de seguridad, manual, registros de migración y prueba `tests_rename` | Explicar o comprobar la migración |
| `upgrade-test.sh`, `e2e/upgrade.mjs` | Instalan y ejecutan los paquetes antiguos `ssh-manager` para probar la actualización |
| Nombres internos `sshm-*` (62 archivos), `SSHM_*` (48), `sshm://` (12), `sshm_` (39) | Decisión del responsable: no son visibles y renombrarlos solo añade riesgo |

**3. Históricas, mantenidas:**

- las entradas del registro de cambios anteriores a la 0.11.0;
- ADR-47 (identificador y rutas de la 0.9.1);
- los informes de las fases 2 a 9, con su nota histórica;
- los paquetes `.deb` antiguos en `target/release/bundle/deb`, como artefactos de prueba;
- las capturas antiguas de `docs/fase*/capturas`.

## 4. Pruebas y resultados

Todas ejecutadas realmente sobre 0.11.0:

| Prueba | Resultado |
|---|---|
| `cargo test --workspace` con servidores reales (en serie) | **303 superadas**, 0 fallidas, 4 ignoradas (ya existentes). 9 pruebas nuevas: 7 de migración, 1 de rutas y `tests_rename` (datos completos de SSH Manager migrados y abiertos: conexión, contraseña cifrada descifrada, port knocking, ajustes, historial, una sola base, permisos 0700, una contraseña errónea sigue fallando) |
| vitest / tsc / eslint / clippy / fmt | 46/46 / sin errores / sin avisos / sin avisos / correcto |
| E2E X11 (Xvfb), batería completa | **327 comprobaciones superadas**. Ver el apartado 5 sobre transfer5b |
| E2E Wayland (Weston) | **311 comprobaciones superadas** |
| Inicio, identidad visual y metadatos | Ventana «WorkShell», `WM_CLASS` `workshell` (xprop), icono en bloqueo y barra lateral (captura), `app_info` |
| `.deb`: lintian, `desktop-file-validate`, `appstreamcli` | Sin errores ni avisos. AppStream: solo `url-homepage-missing` (URL sin confirmar, igual que antes) |
| Instalación limpia (contenedor Ubuntu 24.04) | Correcta |
| Actualización `ssh-manager` 0.10.0 → `workshell` 0.11.0 | 24 comprobaciones superadas. Paquete antiguo retirado y una entrada de menú; carpetas movidas con enlaces; base renombrada; una sola base; vault sin cambios; conexión, grupo, favorito, port knocking, ajustes, preferencias e historial conservados; contraseña guardada que abre una terminal SSH real sin preguntar; desinstalar, reinstalar y purgar sin perder datos |
| Actualización desde `ssh-manager` 0.9.1 y 0.3.0 | 21 comprobaciones superadas en cada una (sin port knocking, que no existía en esas versiones) |
| SSH, SCP/SFTP, port knocking, operaciones masivas, historial y preferencias | Cubiertos por las baterías anteriores con el binario `workshell` (connections, terminal, transfer, transfer5b, phase9, monitor e historial, phase7) |
| cargo deny / audit / npm audit | Correctos / 0 vulnerabilidades / 0 |

## 5. Problemas encontrados

- **transfer5b falló en la primera batería X11** (3 comprobaciones). La causa era falta de espacio en disco: la prueba mueve unos 13 GB y quedaban 8 GB libres. Tras borrar mis cachés de compilación del nombre antiguo (unos 19 GB), la prueba pasó (16/16) y la batería de Wayland también. No era un fallo del cambio.
- **Categorías del menú.** Con `Network;RemoteAccess;System;`, `desktop-file-validate` avisó de que la aplicación podía salir dos veces en el menú. Se dejó una sola categoría principal.
- **Prueba de actualización.** Una sustitución global en las E2E cambió el texto que la prueba de actualización usa para reconocer la versión antigua. Se corrigió para que acepte ambas.

## 6. Limitaciones y pendientes

- **Identificador** `com.sergioalfaro.workshell` sin confirmar (Q-09). Cambiarlo no afecta a los datos del usuario.
- **Vuelta a SSH Manager:** requiere renombrar `workshell.db` a mano (documentado).
- **Aplazamiento con SSH Manager abierto:** se ha probado con pruebas unitarias de las funciones, no con las dos aplicaciones abiertas a la vez.
- **Sin paquete de transición:** no hay un paquete `ssh-manager` vacío que dependa de `workshell`. No hace falta sin un repositorio APT: `apt install ./workshell_*.deb` retira el antiguo.
- **Validación pendiente** en Debian 13, Ubuntu 26.04 y escritorios reales (GNOME, KDE Plasma, Xfce), incluido el aspecto del icono en sus menús.
- **Comprobación de nombre:** no se ha verificado en los repositorios oficiales de Debian ni de Ubuntu que no exista otro paquete llamado `workshell`.
- **Pendientes para la 1.0.0:** el correo del mantenedor y la URL del repositorio, igual que antes.
