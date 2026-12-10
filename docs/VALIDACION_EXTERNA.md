# Guía de validación externa — WorkShell (candidata a 1.0.0)

Esta guía sirve para validar el paquete en **máquinas reales** antes de publicar la 1.0.0. El equipo de desarrollo solo ha podido probar Ubuntu 24.04 con X11 (Xvfb) y con Wayland (Weston sin pantalla). **Ninguna de las combinaciones de esta guía está validada todavía.** Una combinación cuenta como validada solo cuando alguien completa su hoja de resultados (§8) en una máquina real.

## 1. Matriz de validación

| # | Sistema | Escritorio | Sesión | Notas |
|---|---|---|---|---|
| V1 | Debian 13 | GNOME | Wayland | Sesión por defecto de GNOME |
| V2 | Debian 13 | KDE Plasma | Wayland | Sesión por defecto de Plasma 6 |
| V3 | Debian 13 | KDE Plasma | X11 | «Plasma (X11)» en la pantalla de inicio |
| V4 | Debian 13 | Xfce | X11 | Xfce solo tiene sesión X11 |
| V5 | Ubuntu 26.04 | GNOME (Ubuntu) | Wayland | Las versiones recientes de GNOME ya no ofrecen sesión X11; si no aparece, anótalo y no la cuentes como fallo |
| V6 | Ubuntu 26.04 | Kubuntu (Plasma) o Xubuntu (Xfce) | X11 | Cubre X11 en Ubuntu 26.04 |

Recomendado: una máquina virtual por fila, instalada desde cero con la imagen oficial, actualizada (`sudo apt update && sudo apt full-upgrade`) y con un usuario normal (no root). Haz una instantánea antes de instalar WorkShell para poder repetir.

**Mínimo para publicar la 1.0.0:** V1, V2, V4 y V5 completas y aceptadas. V3 y V6 son muy recomendables.

## 2. Material necesario

- `workshell_<versión>_amd64.deb` y `SHA256SUMS`.
> El candidato 0.9.1 se compiló en Ubuntu 24.04 y pide `libc6 (>= 2.39)`: se instala en Debian 13, Ubuntu 24.04 y Ubuntu 26.04, pero no en Debian 12. El paquete definitivo se compila en CI sobre Debian 12 (`libc6 >= 2.36`) y sirve también para Debian 12.

- `workshell-<fase>.zip` (las fuentes): contiene los guiones de prueba y los servidores SSH de prueba.
- Un servidor SSH de pruebas. Cualquiera de estas opciones sirve:
  - **A. Contenedores del proyecto**, en la misma VM o en otra máquina con Docker:
    ```sh
    unzip workshell-<fase>.zip && cd workshell
    scripts/test-servers.sh up     # puertos 127.0.0.1:2201-2207, usuario alice / alice-test-password
    ```
  - **B. Un servidor propio** de pruebas (no de producción) con usuario y contraseña, y otro usuario con clave pública.

## 3. Comprobaciones del paquete (≈ 10 min por máquina)

Ejecuta cada orden como usuario normal, salvo las que llevan `sudo`.

| Paso | Orden | Resultado esperado |
|---|---|---|
| P1 | `sha256sum -c SHA256SUMS` | `workshell_<versión>_amd64.deb: La suma coincide` (o `OK`) |
| P2 | `echo $XDG_SESSION_TYPE $XDG_CURRENT_DESKTOP` | Lo que dice la matriz (p. ej. `wayland GNOME`, `x11 XFCE`) |
| P3 | `sudo apt install ./workshell_<versión>_amd64.deb` | Termina sin errores; instala `libwebkit2gtk-4.1-0` y demás dependencias si faltaban. **Si apt no resuelve alguna dependencia, la prueba se detiene: es un bloqueo.** |
| P4 | `dpkg -s workshell \| grep -E 'Status\|Version\|Depends'` | `install ok installed`, versión esperada, dependencias de WebKitGTK 4.1 y GTK 3 |
| P5 | `ls -l /usr/bin/workshell /usr/share/applications/workshell.desktop /usr/share/man/man1/workshell.1.gz /usr/share/doc/workshell/` | Existen; en `doc/` están `copyright`, `changelog.gz`, `THIRD-PARTY-LICENSES.gz` y las dos guías |
| P6 | `desktop-file-validate /usr/share/applications/workshell.desktop` (paquete `desktop-file-utils`) | Sin salida |
| P7 | `appstreamcli validate --no-net /usr/share/metainfo/com.sergioalfaro.workshell.metainfo.xml` | Solo el aviso `url-homepage-missing` mientras no haya URL publicada |
| P8 | `man workshell` | Se abre la página de manual |
| P9 | `grep -E '^(License\|Copyright):' /usr/share/doc/workshell/copyright` | `GPL-3+` y `2026 Sergio Alfaro Lorite` |
| P10 | `sudo workshell; echo $?` | Mensaje de que no debe ejecutarse como root y código distinto de 0 |

## 4. Integración con el escritorio (≈ 10 min)

| Paso | Qué hacer | Resultado esperado |
|---|---|---|
| E1 | Busca «WorkShell» en el lanzador (Actividades de GNOME, menú de Plasma, menú Whisker de Xfce) | Aparece **una sola vez**, con su icono, en Internet/Red |
| E2 | Busca también «ssh», «sftp» y, con el sistema en español, «servidor» | Aparece WorkShell |
| E3 | Cambia el idioma de la sesión a español, vuelve a entrar y mira la descripción en el menú | «Gestiona conexiones SSH, terminales y transferencias de archivos» |
| E4 | Ábrelo desde el menú | Ventana con icono correcto en la barra de tareas o el dock (no un icono genérico) |
| E5 | Fija la aplicación en el dock o el panel, ciérrala y ábrela desde ahí | Se abre la misma aplicación; no aparece un segundo icono |
| E6 | Escala de pantalla al 200 % (o un monitor HiDPI) | Texto e iconos nítidos y a escala, nada cortado |
| E7 | **GNOME y Ubuntu:** abre el Centro de software y busca «WorkShell» tras `sudo appstreamcli refresh-cache --force` | Aparece como instalada con su descripción (si no aparece, anótalo como observación, no como bloqueo) |

## 5. Pruebas funcionales a mano (≈ 30 min)

Usa el servidor de pruebas de §2. Las de la columna «Sesión» hay que repetirlas en Wayland y en X11.

| # | Prueba | Resultado esperado | Sesión |
|---|---|---|---|
| F1 | Primer arranque: idioma, contraseña maestra | Llega al Panel; el idioma elegido se aplica a toda la interfaz, menú lateral incluido | |
| F2 | Crear conexión con contraseña (`127.0.0.1:2201`, `alice`) y **Probar** | Todos los pasos en verde; la huella se muestra antes de aceptar | |
| F3 | Abrir terminal; `ls`, `top` (salir con `q`), `nano /tmp/x` | Funciona; los colores y la redimensión de la ventana son correctos | ✔ |
| F4 | Seleccionar texto en la terminal, Ctrl+Mayús+C, y pegar en un editor del sistema | El texto llega | ✔ |
| F5 | Copiar dos líneas en el sistema y pegar en la terminal con Ctrl+Mayús+V | Pide confirmación y pega | ✔ |
| F6 | Transferencias: subir y descargar un archivo de 100 MB por SFTP; repetir con la conexión en SCP | Ambas terminan; mismos tamaños | |
| F7 | Arrastrar un archivo desde el gestor de archivos del escritorio al panel local | El panel muestra la carpeta o el archivo; o, si el escritorio no lo permite, nada se rompe | ✔ |
| F8 | Ajustes → Datos → Copia de seguridad cifrada | Se abre el selector de carpetas **del escritorio** (portal en GNOME y Plasma) y se crea la carpeta | ✔ |
| F9 | Activar las notificaciones, lanzar una descarga larga y cambiar a otra ventana | Al terminar llega una notificación del escritorio con el nombre del servidor y **sin nombres de archivo** | ✔ |
| F10 | Monitor remoto con el servidor conectado | Procesador, memoria y discos con valores | |
| F11 | Ctrl+L, esperar, desbloquear | El contenido se oculta y vuelve; las sesiones siguen abiertas | |
| F12 | Cambiar la contraseña maestra, bloquear y desbloquear con la nueva; abrir terminal con la conexión de F2 | Entra sin pedir la contraseña del servidor | |
| F13 | Introducir mal la contraseña del servidor tres veces y volver a intentarlo | A la cuarta pregunta «¿Volver a intentar el acceso?» | |
| F14 | Suspender la máquina 1 minuto y reanudar con una terminal abierta | La terminal indica desconexión o sigue; se puede reconectar; la aplicación no se cuelga | ✔ |
| F15 | Cambiar el tema del sistema entre claro y oscuro con «Sistema» elegido en Ajustes | La aplicación sigue al sistema | ✔ |

## 6. Actualización, desinstalación y purga (≈ 10 min)

Necesitas el `.deb` anterior (0.9.0) y el candidato.

1. Restaura la instantánea limpia. Instala `sudo apt install ./workshell_0.9.0_amd64.deb`, crea la contraseña maestra, una conexión con contraseña guardada y un grupo.
2. Actualiza: `sudo apt install ./workshell_<candidata>_amd64.deb`.
   - **Esperado:** la aplicación pide la contraseña (no el asistente de primer arranque) y la conexión y el grupo están. La terminal entra sin pedir la contraseña del servidor.
3. `sudo apt remove workshell`.
   - **Esperado:** `ls ~/.local/share/workshell` sigue mostrando `workshell.db`, `vault.json` y `known_hosts`. El menú ya no muestra la aplicación.
4. Reinstala la candidata. **Esperado:** los mismos datos se abren.
5. `sudo apt purge workshell`.
   - **Esperado:** `dpkg -l workshell` no la muestra como instalada y los datos del usuario siguen en su carpeta personal.

También puedes hacerlo de forma automática si la VM tiene Node.js, `webkit2gtk-driver`, `xvfb` y `tauri-driver` (`cargo install tauri-driver --locked`), y los servidores de prueba están arrancados:

```sh
cd workshell && npm ci
sudo scripts/install-test.sh "$PWD/../workshell_<candidata>_amd64.deb"
sudo scripts/upgrade-test.sh ../workshell_0.9.0_amd64.deb ../workshell_<candidata>_amd64.deb
# Esperado: "OK: install, start, permissions and removal checks passed"
#           "OK: upgrade 0.9.0 -> <candidata>, removal, reinstall and purge keep the user's data"
```

## 7. Pruebas automáticas opcionales (≈ 45 min, solo en VMs de desarrollo)

Para repetir en Debian 13 o Ubuntu 26.04 la batería de extremo a extremo que pasa en Ubuntu 24.04. Necesita las herramientas de compilación (`libwebkit2gtk-4.1-dev build-essential pkg-config librsvg2-dev libssl-dev`), Rust 1.94+, Node 22, `webkit2gtk-driver`, `xvfb`, `weston` y `xwayland`.

```sh
cd workshell && npm ci && cargo install tauri-driver --locked
scripts/test-servers.sh up
npx tauri build --no-bundle
for t in smoke connections terminal transfer transfer5b phase7 security; do
  xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/$t.mjs target/release/workshell || echo "FALLO: $t"
done
for t in smoke terminal transfer; do scripts/wayland-run.sh node e2e/$t.mjs target/release/workshell || echo "FALLO Wayland: $t"; done
```

**Esperado:** ninguna línea `FALLO` y el resumen de cada suite sin `✘`. Estas pruebas no sustituyen a §4 y §5, porque usan un servidor gráfico virtual y no el escritorio real.

## 8. Criterios de aceptación y hoja de resultados

Una combinación de la matriz queda **aceptada** si:

- P1–P10 son correctos;
- E1–E6 son correctos;
- F1–F15 son correctos;
- §6 es correcto en al menos una de las combinaciones de cada distribución.

Cualquier fallo de P3, F1, F2, F3, F12 o §6 (pérdida de datos) **bloquea la publicación**. Los demás fallos se valoran uno a uno.

Copia esta hoja una vez por combinación:

```
Combinación: V__   Fecha: ____   Persona: ____
Sistema y versión exacta (lsb_release -ds): ______________________
Escritorio y versión: ____________   Sesión (XDG_SESSION_TYPE): ______
Versión de WorkShell (dpkg -s): ________   Escala de pantalla: ____

Paquete      P1 _ P2 _ P3 _ P4 _ P5 _ P6 _ P7 _ P8 _ P9 _ P10 _
Escritorio   E1 _ E2 _ E3 _ E4 _ E5 _ E6 _ E7 _
Funcional    F1 _ F2 _ F3 _ F4 _ F5 _ F6 _ F7 _ F8 _ F9 _ F10 _ F11 _ F12 _ F13 _ F14 _ F15 _
Actualizar / desinstalar / purgar (§6): _
(✔ correcto · ✘ fallo · — no aplica)

Fallos (paso, qué pasó, captura, último registro de ~/.local/state/workshell/logs/):
______________________________________________________________

Resultado: ACEPTADA / NO ACEPTADA
```

Para cada fallo, adjunta una captura y el registro obtenido con `SSHM_LOG=debug workshell`. Los registros no contienen secretos.
