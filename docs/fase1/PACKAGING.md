# PACKAGING — Instalación y distribución

## 1. Objetivo

Un paquete `.deb` para amd64 que se instale limpiamente en Debian 13 y Ubuntu 24.04/26.04 LTS, se integre en el menú de aplicaciones, no necesite root para ejecutarse, no instale servicios y no modifique la configuración SSH del sistema.

## 2. Herramienta

El empaquetador de Tauri genera el `.deb` con binario, icono, archivo `.desktop` y dependencias. Se configura desde la sección `bundle.linux.deb` de la configuración de Tauri. No se escriben scripts de mantenedor (`preinst`, `postinst`, `prerm`, `postrm`): no son necesarios.

## 3. Decisión clave: compilar sobre la base más antigua soportada

Un binario compilado en Debian 13 enlaza con su glibc y **no arrancaría** en sistemas con una glibc anterior, como Ubuntu 24.04. La documentación de Tauri recomienda compilar en el sistema más antiguo que se quiera soportar y que tenga WebKitGTK 4.1.

**Decisión:** compilar en un contenedor **Debian 12** (glibc 2.36, `libwebkit2gtk-4.1-dev` disponible en sus repositorios). El resultado funciona en Debian 12, Debian 13, Ubuntu 24.04 y 26.04. Ubuntu 22.04 se consideraría «sin soporte probado».

Las pruebas de instalación y E2E se ejecutan después en Debian 13 y Ubuntu (ver `TESTING_STRATEGY.md`).

## 4. Contenido del paquete

| Elemento | Ruta |
|----------|------|
| Binario | `/usr/bin/workshell` |
| Entrada de escritorio | `/usr/share/applications/<app-id>.desktop` |
| Iconos | `/usr/share/icons/hicolor/{16x16,24x24,32x32,48x48,64x64,128x128,256x256,512x512}/apps/workshell.png` (SVG escalable: pendiente, no hay original vectorial del icono) |
| Metadatos AppStream (para centros de software) | `/usr/share/metainfo/com.sergioalfaro.workshell.metainfo.xml` (desde la 0.9.1; la URL se añadirá al publicarse) |
| Copyright (DEP-5) y licencias de terceros | `/usr/share/doc/workshell/copyright` y `THIRD-PARTY-LICENSES.gz` (460 crates, 64 paquetes npm, con los textos completos; incluye SQLCipher y OpenSSL compilados dentro) |
| Registro de cambios | `/usr/share/doc/workshell/changelog.gz` (desde `src-tauri/packaging/changelog.json`) |
| Guías de usuario | `/usr/share/doc/workshell/user-guide.en.md.gz` y `guia-usuario.es.md.gz` |
| Página de manual breve | `/usr/share/man/man1/workshell.1.gz` |

`<app-id>` es el identificador reverse-DNS pendiente de definir (p. ej. `io.github.<usuario>.SshManager`).

## 5. Metadatos del paquete

| Campo | Valor |
|-------|-------|
| Package | `workshell` desde la 0.11.0 (hasta la 0.10.0, `ssh-manager`). Declara `Conflicts: ssh-manager` y `Replaces: ssh-manager`: instalarlo retira el paquete antiguo y deja una sola entrada en el menú (ADR-50) |
| Architecture | `amd64` |
| Section | `net` |
| Priority | `optional` |
| Maintainer | `Sergio Alfaro Lorite <pending@invalid>`: el correo es un marcador (dominio reservado `.invalid`) hasta que se publique el real (no se inventa) |
| Homepage | Pendiente (URL del repositorio) |
| Description | Corta: «Graphical SSH connection, terminal and file transfer manager»; larga en inglés |

### Dependencias

| Tipo | Paquetes | Motivo |
|------|----------|--------|
| Depends | `libwebkit2gtk-4.1-0`, `libgtk-3-0` | Las declara el empaquetador de Tauri automáticamente; motor de la interfaz |
| Depends | `libc6 (>= <glibc de la compilación>)`, `libgcc-s1` | Las añade `scripts/package-extras.mjs`: el empaquetador de Tauri no las detecta (lintian `missing-dependency-on-libc`). En CI (Debian 12) queda `libc6 (>= 2.36)` |
| Recommends | — | Ninguna necesaria |
| Suggests | — | Se quería sugerir `openssh-client`, pero el empaquetador de Tauri no admite el campo `Suggests`; se documenta en la guía de instalación |

SQLCipher (y el OpenSSL que usa) va enlazado de forma estática: no se depende de `libsqlite3-0` ni de `libssl3`/`libssl3t64`, cuyo nombre cambia entre Debian 12, Debian 13 y Ubuntu. El empaquetador de Tauri 2.13 añade además un complemento de GStreamer (`/usr/lib/workshell/gstreamer-1.0/libgsttauriasset.so`) que la aplicación no usa; se estudiará retirarlo en la Fase 8. No se usa bandeja del sistema, por lo que no se depende de `libayatana-appindicator`.

## 6. Archivo `.desktop`

Campos previstos:

| Clave | Valor |
|-------|-------|
| Type | Application |
| Name | WorkShell |
| GenericName | SSH Client (traducido: «Cliente SSH», «Client SSH», «Bezero SSH»…) |
| Comment | Traducido a los 8 idiomas |
| Exec | `workshell` |
| Icon | `<app-id>` |
| Terminal | false |
| Categories | `Network;RemoteAccess;` (sin `System`, que duplicaba la entrada en el menú; aviso de `desktop-file-validate`) |
| Keywords | ssh;sftp;scp;terminal;server;remote; (traducidas) |
| StartupWMClass | Igual que la clase de ventana de la app (verificar en GNOME para que el icono del panel sea correcto) |
| SingleMainWindow | true |

Se genera desde la plantilla `src-tauri/linux/workshell.desktop.hbs`, porque las categorías predefinidas de Tauri no las incluyen. `Name` es literal («WorkShell»): la plantilla daba el nombre del paquete en minúsculas. `scripts/build-deb.sh` lo valida con `desktop-file-validate` en cada compilación.

## 7. Icono

- Diseño propio: forma geométrica morada (terminal/llave estilizada) legible a 16 px; versión SVG maestra y PNG generados.
- No se usan logotipos de terceros (OpenSSH, Tux, etc.).
- Se entregará una propuesta en la Fase 2 para tu aprobación.

## 8. Datos del usuario

| Dato | Ubicación |
|------|-----------|
| Base de datos y known_hosts propio | `~/.local/share/workshell/` |
| Logs | `~/.local/state/workshell/logs/` |
| Caché | `~/.cache/workshell/` |

El paquete **nunca** crea, modifica ni borra nada en el directorio personal; la aplicación crea sus directorios en el primer arranque.

## 9. Instalación, actualización y desinstalación

| Operación | Comportamiento |
|-----------|----------------|
| Instalar | `apt install ./workshell_<versión>_amd64.deb` (resuelve dependencias). Doble clic en el centro de software también |
| Actualizar | Instalar el `.deb` nuevo. Los datos del usuario se conservan; la app migra la base de datos en el siguiente arranque, con copia de seguridad previa |
| Desinstalar | `apt remove workshell`: elimina los archivos del paquete. Los datos del usuario **se conservan** |
| Purgar | `apt purge workshell`: igual que eliminar (el paquete no instala archivos de configuración en `/etc`). Los datos del usuario se conservan, conforme a la política de Debian |
| Borrar datos del usuario | Desde la app (*Ajustes → Datos locales → Borrar todos los datos*) o manualmente eliminando los tres directorios de la sección 8; documentado en la guía de instalación |

No se instalan servicios systemd, tareas programadas, reglas udev, grupos ni usuarios. La aplicación se ejecuta siempre como el usuario normal.

## 10. Calidad del paquete

- `lintian` sin errores (los avisos se justifican uno a uno). `scripts/build-deb.sh` compila el paquete con los archivos extra y falla si lintian da errores. Resultado de la 0.9.1, con el perfil por defecto: sin errores ni avisos, salvo el correo provisional. Con `--pedantic -I` quedan:
  - `bogus-mail-host` y `bogus-mail-host-in-debian-changelog`: el correo provisional `pending@invalid` (Q-07). Se suprimen en el script hasta tener el dato real;
  - `spelling-error-in-binary`: textos de dependencias compiladas, no nuestros;
  - `binary-has-unneeded-section` (ya resuelto en `/usr/bin/workshell`, a cuya sección `.comment` se le aplica `objcopy` antes de empaquetar) y `hardening-no-fortify-functions`, que quedan solo en `libgsttauriasset.so`: complemento de GStreamer que añade el empaquetador de Tauri 2.13 y que su configuración no permite quitar. La aplicación no lo usa.
- Prueba de actualización y desinstalación: `scripts/upgrade-test.sh OLD.deb NEW.deb` (actualizar, desinstalar, reinstalar y purgar conservan los datos del usuario, que siguen abriéndose).
- `desktop-file-validate` sin errores. `appstreamcli validate`: solo `url-homepage-missing` hasta publicar la URL.
- Pruebas de instalación y desinstalación en contenedores limpios en cada CI y en máquinas virtuales antes de cada versión.
- Comprobación de que tras `apt remove` no quedan archivos del paquete en el sistema.

## 11. Versionado y publicación

- Versionado semántico; primera versión pública `1.0.0` al cerrar la Fase 8; versiones previas `0.x`.
- Sumas SHA-256 publicadas junto al `.deb`.
- Firma del paquete o de las sumas (GPG o Sigstore): pendiente de decidir según dónde se publique (Q-09).
- Un repositorio APT propio queda fuera de la v1.

## 12. Documentación de instalación (Fase 8)

Hecha en la Fase 8: `docs/user/user-guide.en.md` y `docs/user/guia-usuario.es.md`, incluidas en el paquete. Contienen: requisitos, instalación desde `.deb`, primer arranque, actualización, desinstalación, borrado de datos, ubicación de logs, y solución de problemas frecuentes (pantalla en blanco con algunos controladores gráficos en WebKitGTK, agente SSH no detectado, permisos de claves).

## Transición de SSH Manager a WorkShell (0.11.0)

| Qué | Antes (≤ 0.10.0) | Desde 0.11.0 |
|---|---|---|
| Paquete | `ssh-manager` | `workshell` (`Conflicts`/`Replaces: ssh-manager`) |
| Binario | `/usr/bin/ssh-manager` | `/usr/bin/workshell` |
| Entrada de menú | `ssh-manager.desktop` | `workshell.desktop` (`StartupWMClass=workshell`) |
| Identificador | `com.sergioalfaro.sshmanager` | `com.sergioalfaro.workshell` (provisional, pendiente de confirmación). El AppStream declara `<replaces>` del anterior |
| Documentación | `/usr/share/doc/ssh-manager/` | `/usr/share/doc/workshell/` |
| Datos | `~/.local/share/ssh-manager/ssh-manager.db` | `~/.local/share/workshell/workshell.db`, movidos al primer arranque (enlace con el nombre antiguo) |

`apt install ./workshell_0.11.0_amd64.deb` sobre una instalación de SSH Manager retira `ssh-manager` y deja los datos del usuario intactos hasta que WorkShell arranca y los mueve (no se copian ni se borran). Procedimiento completo: `docs/fase10/MIGRACION_WORKSHELL.md`.
