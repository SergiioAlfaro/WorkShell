# Cierre de la Fase 8 — Candidata 0.9.1 y preparación de la 1.0.0

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 10-12-2026 · Estado: **lista para la validación humana; la 1.0.0 no se publica** porque faltan el correo del mantenedor y la URL del repositorio.

Se ha trabajado solo sobre los puntos pendientes. No hay funciones nuevas ni se ha publicado nada.

## 1. Cambios

### 1.1 Licencia y metadatos

- **Licencia GPL-3.0-or-later** declarada en todos los sitios:
  - `LICENSE` (texto completo);
  - `Cargo.toml` de los 9 *crates*, `package.json` y `tauri.conf.json`;
  - `copyright` DEP-5 (`License: GPL-3+` con su texto y referencia a `/usr/share/common-licenses/GPL-3`);
  - página de manual (AUTOR y COPYRIGHT) y Ayuda → Acerca de (autor y licencia, en los 8 idiomas).
- **Compatibilidad:** las 524 dependencias (460 *crates* y 64 paquetes npm) tienen licencias permisivas o MPL-2.0, todas compatibles con la GPL v3.
- **Mantenedor:** «Sergio Alfaro Lorite». El correo queda como `pending@invalid`, un dominio reservado que no puede confundirse con una dirección real.
- **Identificador:** `com.sergioalfaro.sshmanager`. No afecta a los datos: lo comprueba la prueba de actualización desde la 0.3.0 y desde la 0.9.0.
- **AppStream:** archivo de metadatos nuevo, que valida con un único aviso: falta la URL.
- **URL del repositorio:** no se ha puesto ninguna. Cuando exista, basta con añadir `repository` en `Cargo.toml` y el paquete la usará en `copyright` y AppStream. No se deriva ninguna otra dirección a partir de ella.
- **Versión:** 0.9.1, candidata.

### 1.2 Interfaz en español

- **Traducido:** el menú lateral (Panel, Conexiones, Transferencia de archivos, Monitor remoto, Historial, Grupos, Ajustes, Ayuda / Acerca de) y los títulos de página (Conexiones, Panel, Ajustes, Procesador, Servidor) estaban en inglés y ya están en español.
- **Revisión de los 903 textos de los 8 idiomas:** los que coinciden con el inglés son legítimos (nombres de producto, unidades, formatos, «Terminal», «Local», «Description» en francés…) y quedan en una lista revisada, `src/i18n/same-as-english.json`.
- **Nuevas pruebas** (`src/i18n/usage.test.ts`):
  1. cada clave literal de `t()` usada en el código existe; se comprueban más de 500 llamadas;
  2. ningún texto queda igual que en inglés si no está en la lista;
  3. la lista no tiene entradas obsoletas.

  Probadas a propósito: detectan una clave inexistente y un texto sin traducir.
- **Textos en el código:** el análisis de componentes y la regla ESLint `i18next/no-literal-string` no encuentran textos fuera del sistema central de traducciones.
- **Menú del escritorio:** el `.desktop` lleva la descripción y las palabras clave en los 8 idiomas.

### 1.3 S-03: rotación de la clave de cifrado

- **Plan para la 1.x:** `docs/fase8/PLAN_ROTACION_CLAVE.md`. Cubre:
  - cómo funciona hoy el cifrado y en qué se diferencian la contraseña maestra y la DEK;
  - el procedimiento en 9 pasos con base nueva y renombrados atómicos (nunca `PRAGMA rekey` en su sitio);
  - copias obligatorias y recuperación ante interrupciones en cada paso;
  - prevención de corrupción, migración transaccional y 9 pruebas de integridad.
- **Nada implementado:** no se ha tocado el código de cifrado.
- **Cambio de contraseña maestra verificado** con una prueba nueva (`master_password_change_keeps_every_credential`):
  - contraseña y frase de paso guardadas y el historial de órdenes cifrado siguen intactos;
  - la contraseña antigua deja de abrir y una contraseña actual equivocada no cambia nada;
  - todo se conserva tras reiniciar;
  - la contraseña guardada sigue sirviendo para entrar en el servidor OpenSSH de pruebas sin que se pida.

### 1.4 Paquete Debian

| Revisado | Estado |
|---|---|
| Dependencias | `libc6 (>= 2.39)` (glibc de la máquina de compilación; en CI, Debian 12, será 2.36), `libgcc-s1`, `libwebkit2gtk-4.1-0`, `libgtk-3-0` |
| Copyright | DEP-5, GPL-3+, componentes de terceros y licencias en `THIRD-PARTY-LICENSES.gz` |
| Changelog | Entrada 0.9.1; mantenedor con el marcador de correo |
| Página de manual | AUTOR y COPYRIGHT añadidos |
| Iconos | 16 a 512 px |
| `.desktop` | Valida; nombre único, comentario y palabras clave traducidos |
| AppStream | Nuevo; valida salvo la URL pendiente |
| Instalación, actualización, desinstalación, purga y datos del usuario | Correctos (§2) |

**Lintian:** está resuelto todo lo que se puede resolver con los datos disponibles:
- `binary-has-unneeded-section` en el ejecutable: se elimina `.comment` antes de empaquetar.
- Quedan los errores del correo provisional, informativos de ortografía en textos de dependencias y dos informativos del complemento GStreamer que añade Tauri y que su configuración no permite quitar.

### 1.5 Documentación

- **Guías de usuario** reescritas en inglés y español, con 12 apartados: instalación, primer arranque, conexiones, autenticación, gestión de claves SSH, terminal, SFTP/SCP, monitor, historial, copias de seguridad, seguridad y solución de problemas. Van dentro del paquete; se ha comprobado que son idénticas a las fuentes.
- **Guía de validación externa** (`docs/VALIDACION_EXTERNA.md`):
  - 6 combinaciones de sistema, escritorio y sesión;
  - 10 comprobaciones del paquete, 7 del escritorio y 15 funcionales, cada una con su orden y su resultado esperado;
  - actualización y purga, pruebas automáticas opcionales, criterios de aceptación y hoja de resultados.
- **Publicación de la 1.0.0** (`docs/release/`): lista de comprobación y notas de la versión en inglés y español, marcadas como **borrador**.
- **Documentos de diseño actualizados:** ADR-47, Q-07 (parcialmente resuelta), PACKAGING, SECURITY, TESTING_STRATEGY y README (sección de licencia).

## 2. Pruebas ejecutadas

| Pruebas | Resultado |
|---|---|
| Rust `cargo test --workspace` (con servidores SSH reales) | 256 correctas |
| Integración con Docker: Fases 5b, 6, 8 y servidores del monitor | 5 + 8 + 3 + 3 correctas |
| vitest (incluidas las 3 pruebas nuevas de idiomas) | 37 correctas |
| `clippy -D warnings`, `rustfmt`, `tsc`, ESLint, contraste AA | sin avisos |
| `cargo audit`, `cargo deny` y `npm audit` | sin vulnerabilidades |
| Instalación de la 0.9.1 | correcta |
| Actualizar 0.9.0 → 0.9.1 y 0.3.0 → 0.9.1, desinstalar, reinstalar y purgar | correcto; datos conservados, 0600, y la contraseña guardada funciona |
| Metadatos instalados (`desktop-file-validate`, `appstreamcli`, `man`, `copyright`) | correctos (AppStream: solo falta la URL) |

**Batería de regresión sobre el binario final:**

| Suite | X11 | Wayland |
|---|---|---|
| smoke | 17/17 | 17/17 |
| connections | 18/18 | 18/18 |
| terminal | 67/67 | 67/67 |
| transfer | 29/29 | 29/29 |
| transfer5b | 16/16 | 16/16 |
| phase7 (ahora también el español a 1024×640) | 95/95 | 79/79 (\*) |
| monitor_history | 33/33 | 33/33 |
| security | 21/21 | — |

(\*) En la primera pasada de Wayland fallaron 4 comprobaciones de guardar ajustes, justo cuando el disco del entorno de pruebas estaba al 99 %. Después de liberar espacio (archivos temporales míos), la repetición pasó 79/79. Las 16 comprobaciones de teclado no se cuentan en Wayland porque el compositor sin pantalla no da foco de teclado a la ventana.

## 3. Lo que sigue necesitando validación humana

1. **Debian 13 y Ubuntu 26.04:** no se han probado. La guía `docs/VALIDACION_EXTERNA.md` lo detalla. El mínimo para publicar son las combinaciones V1, V2, V4 y V5.
2. **GNOME, KDE Plasma y Xfce reales**, en Wayland y X11: menú, icono, portal de archivos, notificaciones, portapapeles, HiDPI y suspensión. Solo se ha probado con servidores gráficos virtuales (Xvfb y Weston).
3. **Prueba de usabilidad** con 2 principiantes (Fase 7).
4. **Revisión nativa de las traducciones**, sobre todo euskera y gallego; también el español nuevo del menú.
5. **Licencia de los metadatos AppStream:** propuesta CC0-1.0.

## 4. Lo que falta para publicar la 1.0.0

Está todo en `docs/release/CHECKLIST_1.0.0.md`:

1. Correo del mantenedor y URL del repositorio.
2. La validación del §3.
3. Versión 1.0.0 y entrada en el registro de cambios.
4. **Compilación en CI sobre Debian 12.** El candidato de desarrollo pide glibc 2.39 y no se instala en Debian 12.
5. Sumas de verificación y, si quieres, firma GPG.
6. Publicar solo con tu autorización expresa.
