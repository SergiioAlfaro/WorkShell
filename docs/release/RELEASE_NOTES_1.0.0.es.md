# WorkShell 1.0.0 — Notas de la versión

> **BORRADOR**: no publicado. Se cerrará cuando esté completa la lista de comprobación (`CHECKLIST_1.0.0.md`).

WorkShell es una aplicación de escritorio para Debian y Ubuntu que reúne tus servidores SSH en un solo sitio, abre terminales reales, transfiere archivos y vigila los servidores. Todo lo que guarda va cifrado con una contraseña maestra. Esta es su primera versión pública.

## Novedades

- **Conexiones:** grupos, favoritos y grupos sensibles (producción). Importación desde `~/.ssh/config`, prueba de conexión paso a paso y hosts de salto (ProxyJump).
- **Autenticación:** agente SSH, claves privadas (Ed25519, ECDSA, RSA; OpenSSH o PEM), contraseña e interactiva por teclado (doble factor). Los secretos solo se guardan si lo pides, y siempre cifrados.
- **Identidad del servidor:**
  - las claves desconocidas se confirman siempre con su huella;
  - una clave cambiada detiene la conexión;
  - se leen los `known_hosts` del sistema y del usuario, incluidos los nombres cifrados y `@revoked`.
- **Terminal:**
  - PTY real con pestañas, búsqueda, pegado seguro de varias líneas, confirmación de enlaces y reconexión;
  - se pueden cambiar el tipo de letra, el tamaño, el cursor, los colores y el historial.
- **Transferencia de archivos:**
  - explorador de dos paneles con SFTP, y SCP para servidores sin SFTP;
  - cola persistente con transferencias en paralelo, reintentos automáticos y reanudación;
  - gestión de conflictos que nunca sobrescribe sin preguntar.
- **Monitor remoto:** procesador, memoria, discos, tiempo encendido y carga, sin instalar nada en el servidor.
- **Historial:** historial con búsqueda de conexiones, transferencias y eventos de seguridad, exportable a CSV o JSON. El historial de órdenes es opcional y va cifrado.
- **Panel y ajustes:**
  - Panel personalizable;
  - notificaciones del escritorio;
  - copia de seguridad cifrada y exportación de conexiones sin secretos.
- **Accesibilidad e idiomas:**
  - la interfaz en ocho idiomas: inglés, español, catalán, gallego, euskera, francés, italiano y portugués;
  - WCAG 2.1 AA comprobado automáticamente y uso completo con teclado.

## Seguridad

- **Cifrado:** la contraseña maestra nunca se guarda. Pasa por Argon2id (≈1 s, 128 MiB). La base de datos va cifrada con SQLCipher y cada secreto guardado, otra vez con XChaCha20-Poly1305.
- **Protección del proceso:**
  - las claves viven en memoria bloqueada y se borran al bloquear;
  - otros programas del mismo usuario no pueden leer el proceso;
  - los archivos solo los puedes leer tú;
  - la aplicación no se ejecuta como root.
- **Sin telemetría:** ningún dato sale de tu equipo, salvo las conexiones que abres.
- **Antes de publicar:** una revisión de seguridad según el modelo de amenazas del proyecto no encontró problemas graves. Los dos hallazgos medios están corregidos: las notificaciones ya no muestran nombres de archivo, y la aplicación pregunta antes de reintentar tras tres accesos fallidos.

## Instalación

```sh
sudo apt install ./workshell_1.0.0_amd64.deb
```

Compatible con Debian 12 y 13, Ubuntu 24.04 y 26.04 (amd64); GNOME, KDE Plasma y Xfce; Wayland y X11. La guía de usuario está en `/usr/share/doc/workshell/`.

## Limitaciones conocidas

- La rotación de la clave interna de datos está prevista para la 1.x. El cambio de contraseña maestra funciona y conserva todas las credenciales.
- En una sesión Wayland sin XWayland ni protocolo *data-control*, copiar y pegar en la terminal no está disponible.
- Las claves `.ppk` de PuTTY hay que convertirlas antes a formato OpenSSH.
- El monitor remoto solo admite servidores Linux.

## Licencia

GPL-3.0-or-later. Copyright © 2026 Sergio Alfaro Lorite. Licencias de terceros: `/usr/share/doc/workshell/THIRD-PARTY-LICENSES.gz`.
