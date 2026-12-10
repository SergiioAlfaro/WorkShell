# Informe de la Fase 8 — Pruebas y distribución (0.9.0, candidata)

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 10-12-2026 · Estado: **entregada para revisión**

## 1. Resumen

La 0.9.0 es la candidata a primera versión pública. En esta fase:

- **Revisión de seguridad completa** según `SECURITY.md` (informe en `REVISION_SEGURIDAD.md`). No hay hallazgos altos. Los dos medios están corregidos:
  - las notificaciones mostraban nombres de archivo;
  - faltaba pedir confirmación tras 3 fallos de autenticación en 5 minutos, para no provocar bloqueos de fail2ban.
- **Paquete completo y limpio para lintian:** copyright, registro de cambios, página de manual, licencias de terceros con sus textos completos y guías de usuario. La entrada de menú muestra «SSH Manager» una sola vez y hay iconos de 16 a 512 px.
- **Actualización, desinstalación y purga** probadas con datos reales: desde la 0.3.0 y desde la 0.8.0, los datos se conservan y la contraseña guardada sigue funcionando.
- **Batería E2E completa en X11 y en Wayland**, más 21 sondas de seguridad desde la WebView.
- **Guía de usuario** en inglés y español (instalación, uso y solución de problemas), incluida en el paquete.
- **Historial:** índice nuevo (migración v5). La consulta más lenta con 100 000 eventos pasa de unos 300 ms a unos 35 ms.

## 2. Criterios de aceptación

| Criterio (ROADMAP F8) | Estado | Evidencia |
|---|---|---|
| Batería E2E verde en Debian 13 y Ubuntu 24.04/26.04, X11 y Wayland | ⚠️ Parcial | **Ubuntu 24.04: verde en X11 y en Wayland** (§4). Debian 13 y Ubuntu 26.04 no se pueden probar aquí: no hay imágenes ni red para descargarlas. Quedan en el trabajo `install-test` de CI y para vuestras máquinas virtuales. |
| Revisión de seguridad con informe; hallazgos altos corregidos | ✅ | `REVISION_SEGURIDAD.md`: 0 altos; 2 medios corregidos con pruebas; S-03 pendiente de vuestra decisión. |
| `lintian` sin errores | ✅* | Perfil por defecto: sin errores ni avisos. *Solo queda el correo provisional `pending@invalid` (Q-07), que lintian marca como error hasta tener el dato real. |
| Instalación, actualización y desinstalación limpias; datos conservados | ✅ | `scripts/install-test.sh` y `scripts/upgrade-test.sh`. Faltan las máquinas virtuales limpias de la validación final. |
| Menú con icono correcto en GNOME, KDE y Xfce | ⏳ Os toca a vosotros | `.desktop` validado con `desktop-file-validate` e iconos de 16 a 512 px. Hay que verlo en cada escritorio real. |
| Documentación en inglés y español | ✅ | `docs/user/user-guide.en.md` y `docs/user/guia-usuario.es.md`; en el paquete en `/usr/share/doc/ssh-manager/`. Página de manual `ssh-manager(1)`. |
| Licencias de terceros incluidas | ✅ | `/usr/share/doc/ssh-manager/THIRD-PARTY-LICENSES.gz`: 460 crates y 64 paquetes npm con los textos de licencia, también SQLCipher y OpenSSL, que van compilados dentro. La página de Ayuda las lista. |

## 3. Cambios en la aplicación

1. **Confirmación tras fallos de autenticación** (SECURITY §4):
   - tras 3 fallos con un servidor en 5 minutos, el backend devuelve `AUTH_RETRY_CONFIRM`;
   - la interfaz pregunta «¿Volver a intentar el acceso?» y explica fail2ban (en los 8 idiomas);
   - los reintentos automáticos de transferencias no confirman por su cuenta.
2. **Notificaciones:** solo el nombre del servidor, nunca los archivos.
3. **Importar `~/.ssh/config`:** avisa de que `ForwardAgent yes` no se aplica, porque SSH Manager nunca reenvía el agente.
4. **Historial:** migración v5 (índice por duración) y búsqueda de texto con una sola evaluación de FTS.
5. **Paquete:**
   - `scripts/build-deb.sh` y `scripts/package-extras.mjs` generan los archivos extra;
   - dependencias `libc6` y `libgcc-s1`;
   - descripción larga reescrita.
6. **Versión 0.9.0.**

## 4. Pruebas ejecutadas sobre el binario final

| Conjunto | X11 (Xvfb) | Wayland (Weston sin pantalla) |
|---|---|---|
| smoke | 17/17 | 17/17 |
| connections | 18/18 | 18/18 |
| terminal | 67/67 | 67/67 |
| transfer | 29/29 | 29/29 |
| transfer5b | 16/16 | 16/16 |
| phase7 (accesibilidad, ajustes, copia, idiomas) | 87/87 | 71/71 (\*) |
| monitor_history | 33/33 | 33/33 |
| security (21 sondas) | 21/21 | — |

(\*) Un compositor sin pantalla no da foco de teclado a la ventana, así que el recorrido con Tab no se puede comprobar en Wayland; sí está comprobado en X11.

En la ejecución final de Wayland, Weston llevaba XWayland, como GNOME y KDE. La ventana de la aplicación es cliente Wayland; X11 solo sirve de respaldo para el portapapeles.

En una ejecución anterior de esta fase sin XWayland:
- smoke, conexiones, transferencias, transfer5b y monitor pasaron igual;
- la terminal falló al usar el portapapeles: sin XWayland ni protocolo *data-control* no funciona, y la aplicación lo indica con «No se ha podido copiar».

| Otras pruebas | Resultado |
|---|---|
| `cargo test --workspace` con servidores SSH reales | 255 correctas (dos ejecuciones seguidas) |
| Fases 5b, 6 y 8 y servidores del monitor (Docker) | 5 + 8 + 2 + 3 correctas |
| vitest | 33 correctas |
| `clippy -D warnings`, `rustfmt`, `tsc`, ESLint, contraste AA | sin avisos |
| Instalación (`install-test.sh`) | correcta |
| Actualización 0.3.0 → 0.9.0 y 0.8.0 → 0.9.0, desinstalar, reinstalar y purgar | correcta, con los datos intactos y en 0600 |
| `cargo audit`, `cargo deny` y `npm audit` | sin vulnerabilidades |
| Búsqueda de la contraseña de prueba en datos, registros y caché tras toda la batería | 0 coincidencias |

Las pruebas usan los servidores OpenSSH de `test/ssh-servers`, que en este entorno se construyen sobre Ubuntu 24.04.

Un par de cosas que salieron por el camino:
- La prueba `transfer5b` dejaba 4,5 GB en el servidor cuando las sesiones de transferencia ya se habían cerrado, y eso acabó llenando el disco. Ahora abre una sesión propia para limpiar.
- CI ejecuta además las sondas de seguridad y smoke, terminal y transferencias en Wayland.

## 5. Lo que queda fuera y por qué

- **Debian 13 y Ubuntu 26.04:** no hay imágenes en el entorno. El trabajo de CI está listo y hacen falta máquinas virtuales para la batería E2E.
- **Comprobación visual del menú** en GNOME, KDE y Xfce: requiere escritorios reales.
- **AppStream y el icono SVG:** dependen del identificador definitivo y de una licencia (Q-07), y no existe un original vectorial del icono.
- **Rotación de la DEK** (S-03): propongo dejarla para la v1.x.
- El complemento de GStreamer que añade el empaquetador de Tauri sigue en el paquete. No se usa y la configuración de Tauri no permite quitarlo.

## 6. Lo que necesito de vosotros

1. **Aprobar la Fase 8** o indicar cambios.
2. **Q-07:** licencia del proyecto, nombre y correo del mantenedor, URL e identificador de la aplicación. Con eso:
   - el `copyright` deja de decir «pendiente»;
   - lintian queda totalmente limpio;
   - se pueden añadir los metadatos AppStream;
   - se publica la **1.0.0**, que según `PACKAGING.md` es la primera versión pública.
3. **S-03 (rotación de la DEK):** ¿os parece bien dejarla para la v1.x?
4. **Validación final en vuestras máquinas:**
   - Debian 13 y Ubuntu 26.04: `scripts/install-test.sh`, `scripts/upgrade-test.sh` y la batería E2E;
   - el menú en GNOME, KDE y Xfce;
   - la prueba de usabilidad de la Fase 7, si no la habéis hecho;
   - la revisión nativa de las traducciones.
5. **Menú lateral en español:** en es, el menú y la página de ajustes siguen en inglés (Dashboard, Connections, Settings…), como en la especificación original. En los demás idiomas están traducidos. ¿Lo traduzco también en español?
