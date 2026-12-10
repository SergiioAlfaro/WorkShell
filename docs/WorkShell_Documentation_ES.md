---
title: WorkShell
subtitle: Documentación de usuario y técnica
version: 0.11.0
date: 10 de diciembre de 2026
author: Sergio Alfaro Lorite
license: GPL-3.0-or-later
---

# 1. Portada

**WorkShell — Advanced SSH Server Management Platform.** Documentación de usuario y técnica, versión 0.11.0. Aplicación de escritorio para Linux (Debian y Ubuntu). Hasta la versión 0.10.0 se llamaba **SSH Manager** (apartado 8.1). Autor y mantenedor: Sergio Alfaro Lorite. Licencia: GNU GPL versión 3 o posterior.

La portada gráfica de este PDF se genera automáticamente a partir de los metadatos de este archivo.

# 2. Control del documento

| Campo | Valor |
|---|---|
| Documento | `docs/WorkShell_Documentation_ES.md` (fuente) y `docs/WorkShell_Documentation_ES.pdf` (generado) |
| Versión de la aplicación | 0.11.0 (cambio de nombre de SSH Manager a WorkShell; sin cambios de funcionamiento respecto a la 0.10.0) |
| Fecha | 10 de diciembre de 2026 |
| Estado | Versión de desarrollo, no publicada. No existe una versión 1.0.0 ni un lanzamiento en GitHub |
| Generación | `python3 scripts/docs/build_pdf.py` (Markdown → PDF con ReportLab) |
| Capturas | Reales, tomadas con WorkShell 0.11.0 por la prueba `e2e/phase9.mjs` contra los servidores de prueba, con la interfaz en español |
| Idioma | Español |

**Convenciones.** Los nombres de botones y opciones aparecen en **negrita**; las rutas, órdenes y valores técnicos, en `monoespaciado`. Cuando algo no está implementado o no se ha validado, se dice expresamente, normalmente en el apartado 34.

# 3. Índice

El índice con números de página aparece al principio del PDF y se genera a partir de los títulos de este documento.

# 4. Introducción

WorkShell reúne en una sola aplicación las tareas habituales de quien administra servidores Linux por SSH:

- guardar conexiones, ordenadas por grupos;
- abrir terminales reales;
- transferir archivos con SFTP o SCP;
- ver el estado de un servidor (procesador, memoria, discos) sin instalar nada en él;
- consultar un historial de lo que se ha hecho.

Todo lo que guarda la aplicación (servidores, contraseñas, historial) va cifrado con una contraseña maestra que solo conoce el usuario.

Desde la versión 0.11.0 el proyecto se llama **WorkShell** (antes, SSH Manager). El cambio es solo de identidad: los datos de las instalaciones anteriores se heredan solos (apartado 8.1).

La Fase 9 añadió dos funciones:

1. **Port knocking por servidor.** Antes de conectar, la aplicación puede enviar una secuencia secreta de llamadas TCP o UDP para que el servidor abra su puerto SSH.
2. **Operaciones masivas.** Una nueva sección de la barra lateral ejecuta un comando, envía archivos o descarga archivos en varios servidores a la vez, con un resultado independiente para cada uno.

Este documento explica cómo usar la aplicación, cómo está construida y qué se ha probado, sin ocultar sus límites.

# 5. Objetivos del proyecto

- **Seguridad por defecto:** nada sensible en texto plano, verificación estricta de las claves de servidor y ningún cambio en la configuración SSH global del usuario.
- **Sencillez:** un usuario sin experiencia debe poder crear una conexión y transferir un archivo sin ayuda; las acciones peligrosas siempre piden confirmación.
- **Fiabilidad:** cada operación informa de su resultado real. Una transferencia parcial no se presenta como completa, y una operación masiva nunca se resume como «todo correcto» si un servidor falló.
- **Integración con Linux:** paquete `.deb`, menú de aplicaciones, rutas XDG, X11 y Wayland.
- **Accesibilidad e idiomas:** WCAG 2.1 AA y ocho idiomas (inglés, español, catalán, gallego, euskera, francés, italiano y portugués).

# 6. Alcance y estado de la versión 0.11.0

| Área | Estado en 0.11.0 |
|---|---|
| Bóveda cifrada y contraseña maestra | Implementado (Fases 2 y 8) |
| Conexiones, grupos, importación de `~/.ssh/config` | Implementado (Fase 3) |
| Terminal SSH con pestañas | Implementado (Fase 4) |
| SFTP, SCP, cola persistente y reintentos | Implementado (Fases 5a y 5b) |
| Monitor remoto sin agente e historial | Implementado (Fase 6) |
| Ajustes, Panel personalizable, 8 idiomas, accesibilidad | Implementado (Fase 7) |
| Revisión de seguridad, paquete `.deb`, guías | Implementado (Fase 8) |
| Port knocking por servidor | Implementado (Fase 9) |
| Operaciones masivas (comandos, envío y descarga) | Implementado (Fase 9) |
| **Nombre WorkShell, icono nuevo y migración de datos de SSH Manager** | **Implementado en la 0.11.0** |
| Publicación 1.0.0 | **No realizada.** Faltan el correo definitivo del mantenedor y la URL del repositorio, y no hay autorización de publicación |

# 7. Requisitos del sistema

| Requisito | Detalle |
|---|---|
| Sistema operativo | Linux de 64 bits (x86_64) con WebKitGTK 4.1. Paquete `.deb` para Debian 13 y Ubuntu 24.04 o posteriores |
| Escritorio | X11 o Wayland |
| Memoria | El objetivo medido es menos de 280 MiB con uso normal (RNF-12) |
| Servidores remotos | Cualquier servidor SSH. El Monitor solo funciona con servidores Linux. SFTP o `scp` para las transferencias |
| Port knocking | Que el servidor tenga un servicio de port knocking (por ejemplo, `knockd`) configurado por su administrador |
| Usuario | Un usuario normal. La aplicación se niega a ejecutarse como `root` |

**Validación real:** se ha probado en Ubuntu 24.04 con X11 (Xvfb) y Wayland (Weston sin pantalla). Debian 13, Ubuntu 26.04 y los escritorios GNOME, KDE Plasma y Xfce reales siguen pendientes (apartado 34).

# 8. Instalación

1. Instala el paquete con `sudo apt install ./workshell_0.11.0_amd64.deb`. APT resuelve las dependencias, como WebKitGTK.
2. Abre **WorkShell** desde el menú de aplicaciones o ejecuta `workshell` en una terminal.
3. Para actualizar, instala el paquete nuevo de la misma forma. Los datos se conservan.
4. Para desinstalar, usa `sudo apt remove workshell`. Los datos del usuario (en `~/.local/share/workshell`) no se borran.

Las actualizaciones desde versiones anteriores se prueban con `scripts/upgrade-test.sh` (apartado 33).

**8.1 Venir de SSH Manager.** Hasta la 0.10.0 la aplicación se llamaba SSH Manager (paquete `ssh-manager`). Para pasar a WorkShell:

1. Cierra SSH Manager.
2. Instala `workshell_0.11.0_amd64.deb`. APT retira el paquete `ssh-manager` (WorkShell lo declara en `Conflicts` y `Replaces`), así que en el menú queda una sola entrada.
3. Abre WorkShell y desbloquéalo con tu contraseña maestra de siempre.

En el primer arranque, WorkShell renombra las carpetas `~/.local/share/ssh-manager`, `~/.local/state/ssh-manager` y `~/.cache/ssh-manager` a `…/workshell`, deja enlaces simbólicos con el nombre antiguo y renombra `ssh-manager.db` a `workshell.db`. No se copia ni se borra nada. Conexiones, grupos, favoritos, port knocking, credenciales cifradas, historial y preferencias quedan exactamente igual.

| Caso | Comportamiento |
|---|---|
| SSH Manager abierto | La migración se aplaza: se usan las carpetas antiguas tal cual |
| Existen las dos carpetas | No se toca ninguna; la antigua aparece en Ajustes → Datos |
| El renombrado falla | Se siguen usando las carpetas antiguas, sin copiar |
| Copia de seguridad antigua (`ssh-manager.db`) | Se restaura igual; el archivo se renombra al arrancar |

Procedimiento completo, incluida la vuelta atrás: `docs/fase10/MIGRACION_WORKSHELL.md`.

# 9. Primer arranque y contraseña maestra

En el primer arranque, un asistente de tres pasos:

1. permite elegir el idioma;
2. explica cómo se protegen los datos;
3. pide crear la contraseña maestra.

La contraseña maestra no se guarda en ningún sitio. A partir de ella, con Argon2id, se obtiene la clave que abre la base de datos cifrada (SQLCipher) y los secretos (XChaCha20-Poly1305).

> **Importante:** si olvidas la contraseña maestra no hay forma de recuperar los datos. Solo queda restablecer la aplicación, lo que borra todo.

La aplicación se bloquea:

- manualmente, con **Bloquear** o Ctrl+L;
- tras un tiempo de inactividad (por defecto, 10 minutos).

Al bloquearla, la interfaz olvida todo lo que mostraba y los **comandos masivos en curso se cancelan** (apartado 25).

![Pantalla de desbloqueo de WorkShell con el icono nuevo](images/screens/ws-01-unlock.png)

# 10. Interfaz general

La ventana tiene tres zonas:

- una **barra lateral plegable** (Ctrl+B);
- el **área central**;
- una **barra de estado** con las sesiones y transferencias activas.

El tema puede ser claro u oscuro, siempre con morado como color principal.

| Sección | Atajo |
|---|---|
| Panel | Ctrl+1 |
| Conexiones | Ctrl+2 |
| Transferencia de archivos | Ctrl+3 |
| Terminal | Ctrl+4 |
| Monitor remoto | Ctrl+5 |
| Historial | Ctrl+6 |
| **Operaciones masivas** (nueva) | **Ctrl+7** |
| Grupos | Ctrl+8 |
| Ajustes / Ayuda | Ctrl+, / F1 |

Los atajos Ctrl+1 a Ctrl+8 siguen el orden de la barra lateral. Operaciones masivas va justo después de Historial.

# 11. Panel

El Panel muestra:

- las conexiones favoritas y recientes;
- las sesiones activas;
- las transferencias;
- la última medida del monitor de cada servidor;
- la actividad reciente.

Las tarjetas se pueden ocultar, mostrar y reordenar, y el orden se conserva al reiniciar.

# 12. Gestión de conexiones

Cada conexión guarda:

- nombre, servidor (IP o dominio), puerto y usuario;
- grupo, descripción y si es favorita;
- métodos de autenticación en orden de preferencia;
- clave privada y, si se quiere, contraseña y frase de paso guardadas cifradas;
- servidor de salto (ProxyJump), protocolo de transferencia y opciones (tiempo de espera, *keepalive*, compresión, algoritmos antiguos);
- desde la 0.10.0, **port knocking** (apartados 21–23).

El formulario tiene cuatro pestañas: **General**, **Autenticación**, **Avanzado** y **Port knocking**. Las acciones de una conexión son:

- **Conectar** y **Abrir terminal**;
- **Probar**: conecta, comprueba SFTP y SCP, y desconecta;
- **Editar**, **Duplicar** y **Eliminar**. Eliminar una conexión de un grupo sensible exige escribir su nombre.

También se pueden importar entradas de `~/.ssh/config` sin modificar ese archivo.

# 13. Grupos

Los grupos ordenan las conexiones y tienen nombre, color y descripción.

Un grupo puede marcarse como **sensible** (por ejemplo, Producción). En un grupo sensible hacen falta confirmaciones reforzadas para borrar servidores y, desde esta fase, para cualquier operación masiva que incluya alguno de sus servidores.

# 14. Autenticación y claves SSH

Métodos admitidos, en el orden que elija el usuario:

- agente SSH;
- clave pública;
- contraseña;
- teclado interactivo.

Las claves privadas nunca se copian ni se modifican: la aplicación las lee desde su ruta en cada conexión. Las contraseñas y frases de paso solo se guardan si el usuario lo pide, y siempre cifradas.

Tras tres fallos de autenticación con un servidor en cinco minutos, la aplicación pide confirmación antes de volver a intentarlo, para no provocar bloqueos de tipo fail2ban.

# 15. Verificación de claves de host

La primera conexión a un servidor muestra su huella SHA256. El usuario elige entre:

- **Rechazar**;
- **Aceptar solo esta vez**;
- **Aceptar y recordar**: se guarda en un `known_hosts` propio de la aplicación y, si se marca la casilla, también en `~/.ssh/known_hosts`.

Si la clave de un servidor conocido **cambia**, la conexión se bloquea y se muestra un aviso destacado. Nunca se acepta en silencio una clave desconocida o cambiada. Esto se aplica igual con port knocking y en las operaciones masivas: cada servidor se verifica por separado.

# 16. Terminal

La terminal es real (xterm.js) y funciona con programas a pantalla completa como `vim`, `htop` o `mc`. Ofrece:

- pestañas por sesión y renombrado;
- copiar y pegar con avisos al pegar varias líneas;
- búsqueda;
- reconexión.

El historial de órdenes es opcional, aproximado y cifrado, y está desactivado por defecto.

# 17. Transferencia de archivos (SFTP y SCP)

El explorador de dos paneles (local y remoto) permite copiar, crear carpetas, renombrar y borrar. La cola de transferencias:

- ejecuta varias a la vez (de 1 a 8, configurable);
- muestra progreso, velocidad y tiempo estimado;
- pregunta qué hacer en cada conflicto de nombres;
- reintenta sola tras perder la conexión;
- deja como «interrumpidas» las transferencias que no terminaron al cerrar la aplicación.

SCP se usa cuando la conexión lo pide o cuando el servidor no ofrece SFTP.

Las transferencias de las operaciones masivas usan esta misma cola, pero con dos diferencias: la política de conflictos está fijada (nunca preguntan) y el protocolo no cambia solo de SFTP a SCP.

# 18. Monitor remoto

Muestra procesador, memoria, swap, discos, tiempo encendido y carga de los servidores conectados, cada 5 segundos por defecto. Solo lee `/proc` y órdenes estándar: no instala nada en el servidor. Si falta algún dato, explica el motivo.

# 19. Historial y actividad

El historial registra conexiones, transferencias, eventos de seguridad y, desde esta fase, **port knocking** y **operaciones masivas** (nueva categoría *Operación masiva*). Ofrece búsqueda, filtros, exportación a CSV o JSON y borrado selectivo.

Nunca se registran contraseñas, claves, puertos de port knocking, el texto de los comandos masivos ni su salida.

![Historial con eventos de operaciones masivas y de port knocking](images/screens/p9-16-history.png)

# 20. Ajustes

Los ajustes cubren:

- idioma y tema;
- bloqueo automático;
- terminal (fuente, tamaño, cursor, tema);
- transferencias (cuántas a la vez y reintentos automáticos);
- monitor e historial (incluido el historial de órdenes);
- notificaciones;
- *known hosts*;
- datos locales: copia de seguridad cifrada y exportación de conexiones sin secretos;
- cambio de la contraseña maestra.

Las operaciones masivas no tienen ajustes globales: la concurrencia y el límite de tiempo se eligen en cada ejecución.

# 21. Port knocking: conceptos

El *port knocking* («llamar a la puerta») es una técnica para que un servidor mantenga cerrado el puerto SSH a todo el mundo y solo lo abra a quien envía antes una secuencia secreta de intentos de conexión a otros puertos.

En el servidor, un servicio como `knockd` vigila esos intentos. Cuando recibe la secuencia correcta desde una dirección, añade una regla temporal al cortafuegos que permite a esa dirección conectar al puerto SSH.

Lo que hace WorkShell:

- envía la secuencia configurada **desde este equipo** al servidor;
- espera a que el puerto SSH se abra;
- solo entonces conecta por SSH.

Lo que **no** hace:

- no configura `knockd` ni toca el cortafuegos del servidor;
- no descubre secuencias: envía la que el usuario le indica, a ese servidor y a esos puertos;
- no considera que SSH funcione solo porque la secuencia terminó: lo comprueba conectando.

El port knocking añade una capa de ocultación; no sustituye a una autenticación robusta. WorkShell mantiene la verificación de la clave del servidor y la autenticación exactamente igual que sin él.

![Flujo de una conexión con port knocking](images/diagram-knocking.png)

# 22. Port knocking: configuración

Edita una conexión y abre la pestaña **Port knocking**.

| Opción | Valores | Por defecto | Para qué sirve |
|---|---|---|---|
| Enviar una secuencia de llamadas antes de conectar | Sí / No | No | Activa o desactiva la función sin borrar la secuencia |
| Secuencia de llamadas | 1–16 pasos; cada uno, puerto 1–65535 y TCP o UDP | — | Los puertos en el orden que espera el servidor |
| Pausa entre llamadas | 0–10 000 ms | 200 ms | Tiempo entre una llamada y la siguiente |
| Espera del puerto SSH | 500–60 000 ms | 3000 ms | Cuánto se espera a que el puerto SSH acepte la conexión |
| Reintentos | 0–10 | 2 | Veces que se repite la secuencia completa si el puerto sigue cerrado |
| Pausa entre reintentos | 0–60 000 ms | 2000 ms | Tiempo antes de repetir la secuencia |

Cada paso se puede subir, bajar o quitar. **Añadir puerto** agrega un paso al final.

![Pestaña Port knocking con la secuencia TCP 7000, UDP 8000, TCP 9000](images/screens/p9-01-knocking-tab.png)

**Probar la secuencia.** Envía la secuencia al servidor y a los puertos del formulario, aunque la conexión no esté guardada, y comprueba si el puerto SSH se abre. No inicia sesión. Mientras tanto muestra «Llamando… intento *n* de *m*» y se puede cancelar.

Los resultados posibles son:

- puerto abierto (con duración e intento);
- puerto cerrado tras *n* intentos;
- nombre no resuelto;
- llamadas que no se pudieron enviar (red caída o no permitida);
- prueba cancelada.

![Resultado de la prueba manual contra el servidor de pruebas knockd](images/screens/p9-02-knocking-test.png)

**Validación.** Los valores fuera de rango se rechazan con un mensaje junto al campo. Si se activa el port knocking en una conexión que usa un servidor de salto, aparece un aviso y no se puede guardar (apartado 23).

**Privacidad.** La secuencia se guarda dentro de la base de datos cifrada. No aparece en:

- los registros (*logs*);
- el historial (solo el número de pasos, los intentos y la duración);
- los eventos de progreso;
- las exportaciones de conexiones, que solo indican si estaba activado.

# 23. Port knocking: funcionamiento y ejemplos

**Paso a paso al conectar:**

1. Se resuelve el nombre del servidor. Se usa solo la **primera dirección** obtenida, para las llamadas y para SSH: el cortafuegos abre el puerto para un origen y un destino concretos.
2. Se envía la secuencia:
   - una llamada **TCP** es un intento de conexión con un límite de 250 ms; que el puerto la rechace o no responda es lo normal y cuenta como llamada hecha;
   - una llamada **UDP** es un datagrama vacío.
3. Tras la última llamada se intenta conectar al puerto SSH dentro de la espera configurada. **Ese mismo socket** se entrega a SSH, así que no hay una segunda conexión que pueda llegar cuando el cortafuegos ya ha vuelto a cerrarse.
4. Si el puerto no se abre, se espera la pausa entre reintentos y se repite la secuencia completa.
5. Si se agotan los intentos, la conexión falla con el mensaje «El port knocking no abrió el puerto SSH. No se ha intentado ninguna conexión SSH».
6. Si el puerto se abre, se sigue como siempre: clave del servidor y autenticación.

El progreso de la conexión y la prueba de conexión muestran el paso **Port knocking** antes de **Conexión de red**:

![Prueba de conexión: el paso Port knocking aparece antes de la conexión de red](images/screens/p9-04-knocking-connection-test.png)

**Ejemplo 1 — configuración típica.** El administrador del servidor `bastion.ejemplo.org` tiene en `knockd`:

```
[openSSH]
    sequence    = 7000:tcp,8000:udp,9000:tcp
    seq_timeout = 10
    command     = /usr/sbin/iptables -I INPUT -s %IP% -p tcp --dport 22 -j ACCEPT
```

En WorkShell se configuran tres pasos: TCP 7000, UDP 8000 y TCP 9000. Se dejan los valores por defecto y se pulsa **Probar la secuencia**. Si el resultado es «El puerto SSH se abrió…», se guarda y se conecta normalmente.

**Ejemplo 2 — servidor lento.** Si el servidor tarda en aplicar la regla, la prueba dice «El puerto SSH siguió cerrado». Sube la **espera del puerto SSH** a 6000 ms o la **pausa entre llamadas** a 500 ms.

**Ejemplo 3 — secuencia incorrecta.** Con los puertos en otro orden (TCP 7000, TCP 9000, UDP 8000) y 1 reintento, la conexión hace dos intentos completos y falla con `PORT_KNOCK_FAILED`. En el historial queda «Port knocking fallido» con 2 intentos, sin los puertos. Este caso se prueba automáticamente (apartado 33).

**Ejemplo 4 — servidor de salto.** Si `app-interna` se alcanza a través de `bastion` y es `bastion` quien usa port knocking, la configuración va en la conexión `bastion`. WorkShell llamará a `bastion` antes de conectarse a él y después saltará a `app-interna`. No se puede activar en `app-interna`, porque las llamadas saldrían de tu equipo y no del salto.

**Ejemplo 5 — servidor sin port knocking.** Una conexión sin la función activada se comporta exactamente igual que en la 0.9.1: no se envía ninguna llamada y no aparece el paso. Así lo comprueban las pruebas de regresión.

# 24. Operaciones masivas: conceptos y selección de servidores

La sección **Operaciones masivas** (Ctrl+7) tiene tres pestañas: **Comandos**, **Enviar archivos** y **Descargar archivos**. Todas siguen el mismo proceso:

1. **Seleccionar** los servidores. Esto no ejecuta nada.
2. **Preparar** la operación.
3. **Confirmar** en un diálogo que muestra exactamente qué se hará y dónde.
4. **Seguir** el resultado de cada servidor.

![Proceso de una operación masiva y resultado independiente por servidor](images/diagram-bulk.png)

**Selector de servidores.** A la izquierda aparecen las conexiones agrupadas:

- La casilla de un **grupo** selecciona el grupo completo. Si después se desmarca uno de sus servidores, queda **excluido** y la casilla del grupo pasa a estado intermedio.
- Se pueden añadir **servidores sueltos** de otros grupos, o de *Sin grupo*, y combinar varios grupos (**grupos mixtos**).
- El filtro busca por nombre, usuario, servidor o descripción.
- Junto al nombre se indica si el grupo es **sensible** y si la conexión entra como **root**.
- El resumen («3 servidores seleccionados») y las etiquetas debajo muestran la lista exacta; cada etiqueta tiene un botón para excluir ese servidor.

![Sección Operaciones masivas, sin ninguna operación todavía](images/screens/p9-05-bulk-empty.png)

La aplicación envía al backend la **lista exacta** de servidores, sin duplicados y con un máximo de 500. Si un servidor ya no existe, la operación no empieza.

# 25. Comandos masivos

**Preparación.**

- **Comando:** se ejecuta tal cual en cada servidor, con el usuario de la conexión y en un intérprete no interactivo, sin terminal. WorkShell **nunca añade `sudo`**. Sin terminal, `sudo` solo funciona si el servidor lo permite sin contraseña.
- **Servidores a la vez:** de 1 a 16 (4 por defecto). Los demás esperan su turno en estado *Pendiente*.
- **Tiempo máximo por servidor:** de 1 s a 24 h (600 s por defecto). Si un servidor tarda más, su comando se detiene y queda en *Error* con «tiempo máximo alcanzado».

Mientras escribes aparecen avisos automáticos:

- **comando destructivo**, en rojo (borrar, detener servicios, formatear, cambiar usuarios…);
- **privilegios elevados** (`sudo`, `su`…);
- **posible secreto** (contraseñas o *tokens*): ese comando no se guardará en el historial de órdenes.

Las reglas están en `src/shared/bulk/command-rules.json` y las usan tanto la interfaz como el backend. Son avisos, no bloqueos.

![Aviso de comando destructivo](images/screens/p9-06-bulk-destructive-warning.png)

**Confirmación.** **Revisar y ejecutar en N servidores…** abre un diálogo con:

- el comando exacto;
- los avisos que correspondan;
- con qué usuario se ejecuta;
- si se guardará en el historial de órdenes;
- la concurrencia y el límite de tiempo;
- la lista completa de servidores.

Si el comando parece destructivo o con privilegios, o hay servidores de un grupo sensible o que entran como root, hay que **escribir el número de servidores** para activar el botón. El backend vuelve a comprobar ese número, de modo que no basta con saltarse la interfaz.

![Diálogo de confirmación con el comando exacto y la confirmación escrita](images/screens/p9-08-bulk-confirm.png)

**Ejecución y resultados.** Cada servidor sigue su propio camino:

- usa una sesión conectada o abre una nueva, verificando la clave y autenticándose como siempre (con port knocking si está configurado);
- ejecuta el comando en un canal aparte;
- devuelve por separado la **salida estándar** y la **salida de errores** (hasta 256 KiB de cada una; se indica si se cortó), el **código de salida** o la señal, y la **duración**.

La salida llega en vivo cada 200 ms.

Un servidor queda en **Completado** solo si el código de salida es 0. Con cualquier otro código, sin conexión o por tiempo agotado queda en **Error**, con el motivo. Un resumen por estado («2 de 3 servidores completados») recuerda que **no hay un éxito global**.

![Resultados por servidor: dos completados y uno con error (código 1)](images/screens/p9-09-bulk-results.png)

**Ejemplo.** En la captura, el comando

```
n=$(cat /etc/sshm-test-name); echo "servidor: $n"; echo "aviso en $n" >&2; [ "$n" != busybox ]
```

se ejecutó en `debian13`, `ubuntu2404` y `busybox`. Los dos primeros terminaron con código 0. `busybox` terminó con código 1 (la última comprobación falla a propósito), y su salida estándar y de errores aparecen por separado.

**Cancelar.** **Cancelar** detiene los servidores en curso (envía SIGTERM y cierra el canal) y los que esperan ya no empiezan. Todos quedan en *Cancelado*. En los servidores OpenSSH de prueba se comprobó que el proceso remoto termina; otros servidores pueden ignorar la señal (apartado 34). Bloquear la aplicación cancela también los comandos en curso.

![Comando en ejecución en tres servidores, antes de cancelarlo](images/screens/p9-10-bulk-running.png)

**Reintentar fallidos.** **Reintentar N fallidos…** no ejecuta nada directamente. Vuelve a la pestaña Comandos con el mismo comando y solo los servidores fallidos o cancelados, para que se revise y se confirme otra vez.

# 26. Envío masivo de archivos

**Preparación (pestaña Enviar archivos):**

- **Archivos y carpetas locales:** una ruta absoluta por línea, o **Añadir archivos…** / **Añadir carpetas…**. Las carpetas se envían con su contenido.
- **Carpeta de destino remota:** común a todos los servidores. Se crea en cada servidor si no existe.
- **Usar otro destino en algunos servidores:** muestra un campo por servidor; si se deja vacío, se usa el común.
- **Protocolo:** SFTP o SCP, el mismo en todos los servidores. No hay cambio automático: con SFTP elegido, un servidor sin SFTP da error en lugar de usar SCP sin avisar.
- **Si un archivo ya existe:** omitirlo, sobrescribirlo o conservar ambos (la copia nueva se renombra a «nombre (1).ext»). La política se aplica sin preguntar.

![Formulario de envío masivo](images/screens/p9-11-bulk-upload-form.png)

**Confirmación.** El diálogo lista los elementos locales, el protocolo, la política de conflictos y el destino de cada servidor. Avisa si se va a sobrescribir. En grupos sensibles o con usuario root exige escribir el número de servidores.

![Confirmación del envío con el destino de cada servidor](images/screens/p9-12-bulk-upload-confirm.png)

**Ejecución.** Cada servidor recibe sus propias transferencias en la cola normal, una por cada carpeta de origen distinta. También aparecen en **Transferencia de archivos**. La concurrencia es la de la cola (Ajustes → Transferencias, de 1 a 8). Para cada servidor se ve el porcentaje, la velocidad mientras copia y el resultado final. Se pueden cancelar todas a la vez y reintentar las que fallaron: solo se repiten los archivos que fallaron o se cancelaron, con las mismas opciones.

![Resultado del envío a tres servidores](images/screens/p9-13-bulk-upload-results.png)

# 27. Descarga masiva de archivos

**Preparación (pestaña Descargar archivos):**

- **Archivos y carpetas remotos:** rutas absolutas, las mismas en todos los servidores.
- **Carpeta local:** debe existir. Dentro, **cada servidor recibe su propia subcarpeta** con el nombre de la conexión, adaptado para el sistema de archivos (por ejemplo, «web 01» pasa a ser `web_01`). Si dos conexiones dan el mismo nombre, se añaden `-2`, `-3`… Así los archivos de distintos servidores nunca se mezclan ni se sobrescriben entre sí.
- **Protocolo** y **conflictos**, como en el envío.

El formulario muestra la carpeta exacta que usará cada servidor antes de confirmar.

![Formulario de descarga con las carpetas locales de cada servidor](images/screens/p9-14-bulk-download-form.png)

**Ejemplo.** Al descargar `/tmp/…/config.txt` y la carpeta `/tmp/…/carpeta` de `debian13`, `ubuntu2404` y `busybox` en `~/descargas`, resulta:

```
~/descargas/debian13/config.txt
~/descargas/debian13/carpeta/dentro.txt
~/descargas/ubuntu2404/config.txt
~/descargas/ubuntu2404/carpeta/dentro.txt
~/descargas/busybox/config.txt
~/descargas/busybox/carpeta/dentro.txt
```

![Resultado de la descarga desde tres servidores](images/screens/p9-15-bulk-download-results.png)

# 28. Seguridad de las operaciones masivas

| Exigencia | Cómo se cumple |
|---|---|
| Nada se ejecuta al seleccionar | Seleccionar solo cambia el estado de la interfaz. Las pruebas E2E comprueban que no se crea ninguna ejecución |
| Confirmación antes de ejecutar | Siempre hay un diálogo con el comando exacto o los elementos y destinos, y la lista de servidores |
| Aviso de comandos destructivos | Reglas compartidas; aviso en rojo, diálogo con borde de peligro y número de servidores escrito |
| Sin root ni sudo por defecto | Se usa el usuario de cada conexión; nunca se añade `sudo`; se avisa si una conexión entra como root y se exige la confirmación escrita |
| Verificación de host y autenticación | Cada servidor abre su sesión con el proceso normal: preguntas de clave desconocida, bloqueo por clave cambiada, port knocking si está configurado |
| Concurrencia limitada | Comandos: de 1 a 16 por ejecución. Transferencias: límite de la cola, de 1 a 8 |
| Cancelable | Cancelar detiene los servidores en curso y en espera; bloquear la aplicación cancela los comandos |
| Sin contraseñas ni claves en el historial | La actividad guarda recuentos, códigos de salida y duración, nunca el comando ni la salida. El historial de órdenes (cifrado y opcional) no guarda comandos que parecen llevar secretos ni los que empiezan por espacio |
| Éxito de uno ≠ éxito global | Estado por servidor y resumen por estado; sin un indicador global de éxito |

Las ejecuciones solo se conservan en memoria: al cerrar la aplicación desaparecen. Los resultados de las transferencias siguen en la cola de transferencias, como cualquier otra.

# 29. Arquitectura técnica

WorkShell es una aplicación **Tauri 2**:

- la interfaz está hecha en **React + TypeScript** y se dibuja en WebKitGTK;
- toda la lógica está en **Rust**.

La interfaz no tiene acceso a la red ni al disco: cada acción es un comando IPC con permiso explícito, y el backend comprueba en cada llamada que la aplicación está desbloqueada.

![Arquitectura con los componentes nuevos de la Fase 9 resaltados](images/diagram-architecture.png)

| Componente | Función | Cambios en la Fase 9 |
|---|---|---|
| `sshm-core` | Modelo, errores, rutas | `PortKnocking`, validación, códigos `PORT_KNOCK_FAILED`, `SESSION_CANCELLED`, `BULK_NOT_FOUND`, categoría de actividad `bulk_operation` |
| `sshm-ssh` | Cliente SSH (russh), `known_hosts` | Nuevo `knock.rs`; paso `knock`; `exec_capture` (stdout/stderr separados, límite, cancelación) |
| `sshm-storage` | SQLCipher y migraciones | Migración v6 (`connections.port_knocking`) |
| `sshm-transfer` | Motor SFTP/SCP | Error `SftpUnavailable` para el protocolo fijo |
| `src-tauri` servicios | Sesiones, transferencias… | `services/bulk.rs`; sesiones cancelables; opciones de transferencia (política, protocolo fijo, `bulkId`, crear destino) |
| `sshm-core/migration.rs` (0.11.0) | Migración de SSH Manager | Renombrado atómico de carpetas con enlace, renombrado de la base, aplazamiento si SSH Manager está abierto (ADR-50) |
| Interfaz | Páginas React | `features/bulk/*`, pestaña `KnockingTab`, espacio de nombres de idioma `bulk` |

**Comandos IPC nuevos:**

- port knocking: `knock_test`, `knock_test_cancel`;
- operaciones masivas: `bulk_command_check`, `bulk_command_start`, `bulk_upload_start`, `bulk_download_start`, `bulk_cancel`, `bulk_retry_transfers`, `bulk_runs_list`, `bulk_run_dismiss`.

**Eventos nuevos:** `sshm://bulk` (estado de la ejecución) y `sshm://bulk-output` (trozos de salida con desplazamiento, para no duplicar texto).

No se ha añadido ninguna dependencia externa nueva: `tokio-util` ya estaba en el espacio de trabajo.

**Decisiones:** ADR-48 (port knocking) y ADR-49 (operaciones masivas), en `docs/fase1/TECHNICAL_DECISIONS.md`.

# 30. Modelo de datos

La base de datos es SQLite cifrada con SQLCipher y versión de esquema 6.

| Tabla | Contenido relevante |
|---|---|
| `connections` | Nueva columna `port_knocking` (JSON, opcional): `{enabled, steps[{port, protocol}], delayMs, timeoutMs, retries, retryIntervalMs}`. `NULL` significa que nunca se configuró |
| `transfers` | Su JSON interno guarda ahora `bulkId`, `conflictPolicy`, `protocolFixed` y `createDestination`. Las transferencias anteriores se leen con valores por defecto |
| `activity_events` | Nuevas acciones: `port_knock_succeeded`, `port_knock_failed`, `port_knock_tested`, `bulk_command_started`, `bulk_command_server`, `bulk_command_finished`, `bulk_upload_started`, `bulk_download_started` |
| `command_history` | Sin cambios. Los comandos masivos entran solo si el historial está activado y no parecen contener secretos |

Las ejecuciones masivas **no** tienen tabla: viven en memoria.

# 31. Seguridad general y privacidad

- **Cifrado en reposo:** base completa con SQLCipher. Secretos con XChaCha20-Poly1305 y una clave derivada de la contraseña maestra con Argon2id. Archivos con permisos 0600 y carpetas 0700.
- **Sin texto plano:** ni contraseñas, ni claves, ni secuencias de port knocking, ni comandos masivos aparecen en registros, exportaciones o notificaciones. Una prueba busca un secreto marcado en todos los archivos de datos y registros, y otra repite la comprobación con la aplicación real.
- **Sin root:** la aplicación se niega a ejecutarse como root.
- **Configuración del usuario intacta:** `~/.ssh/config` y las claves privadas solo se leen. Solo se escribe en `~/.ssh/known_hosts` si el usuario lo pide.
- **Superficie mínima:** política de contenido (CSP) estricta y permisos IPC por comando; la interfaz no puede abrir conexiones ni archivos por su cuenta.
- **Revisión:** la revisión de seguridad de la Fase 8 (`docs/fase8/REVISION_SEGURIDAD.md`) sigue vigente. Las funciones nuevas siguen sus reglas (SECURITY.md §10.1).

# 32. Idiomas y accesibilidad

**Idiomas.** Toda la interfaz nueva está traducida a los ocho idiomas, en el orden: inglés, español, catalán, gallego, euskera, francés, italiano y portugués. Las pruebas automáticas comprueban que:

- todas las claves existen en todos los idiomas;
- ningún texto se ha quedado en inglés por olvido (salvo términos técnicos como «Port knocking», permitidos expresamente);
- cada clave usada en el código existe.

**Accesibilidad.** La pestaña Port knocking, la página Operaciones masivas y el diálogo de confirmación se han analizado con axe-core (WCAG 2.1/2.2 A y AA) **sin infracciones**. Todos los controles tienen nombre accesible (por ejemplo, «Puerto de la llamada 2» o «Grupo completo Producción») y los resultados se anuncian en zonas *aria-live*.

# 33. Pruebas realizadas y resultados

Pruebas ejecutadas realmente el 10 de diciembre de 2026: las de la Fase 9 sobre la 0.10.0 y, de nuevo, toda la batería sobre WorkShell 0.11.0 (apartado 33.1). Los servidores de prueba son contenedores locales; las llamadas de port knocking solo se enviaron a `127.0.0.1` y al contenedor `knock` a través del puente Docker local, **nunca a servidores externos**.

**Servidor de pruebas de port knocking.** Servicio `knock` de `test/ssh-servers`: `knockd` más `iptables`, con el puerto 22 cerrado hasta recibir TCP 7000, UDP 8000 y TCP 9000. La regla se retira a los 30 s.

| Prueba exigida | Dónde se prueba | Resultado |
|---|---|---|
| Configuración de knocking | `tests_phase9::knock_configuration_is_validated_saved_and_kept_out_of_exports`; E2E | Superada |
| Secuencias TCP/UDP | `knock.rs` (unitarias, escuchas locales); E2E y conexión real contra knockd | Superada |
| Reintentos y tiempos de espera | `knock.rs`; `knock_test_reports_open_closed_and_cancelled`; `ssh_wrong_sequence_fails_with_retries_and_no_ssh_attempt` | Superada |
| Integración con SSH | `ssh_knocking_opens_the_port_and_the_session_connects`; E2E (prueba de conexión con el paso) | Superada |
| Servidores sin knocking | `servers_without_knocking_connect_exactly_as_before` y regresión completa | Superada |
| Comandos masivos | `ssh_bulk_command_reports_each_server_independently`; E2E | Superada |
| Concurrencia | `ssh_bulk_concurrency_cancel_timeout_and_large_output` (nunca más de 2 a la vez con límite 2) | Superada |
| Cancelación | Misma prueba (procesos remotos terminados); `bulk_cancel_while_connecting_leaves_no_session`; E2E | Superada |
| Errores individuales | Servidor apagado y código de salida distinto de 0, cada uno en su servidor; E2E | Superada |
| Transferencias SCP masivas | `ssh_bulk_upload_download_conflicts_and_retry` | Superada |
| Transferencias SFTP masivas | Misma prueba y E2E | Superada |
| Descargas desde varios servidores | Misma prueba (carpetas `debian13`, `ubuntu2404`, `debian13-2`); E2E | Superada |
| Conflictos de nombres | Omitir, renombrar y sobrescribir en la misma prueba | Superada |
| Reintentos de transferencias | Destino sin permiso, corregido y reintentado | Superada |
| Seguridad del historial | `bulk_command_errors_are_per_server_and_secrets_stay_out_of_history`; E2E (registros y datos) | Superada |
| Protección de credenciales | Confirmación escrita comprobada en el backend; secretos fuera del disco; `e2e/security.mjs` | Superada |

**Resumen de las ejecuciones:**

- Rust: 294 pruebas del espacio de trabajo con los servidores reales, todas superadas (11 de ellas nuevas de la Fase 9, además de las unitarias de `knock.rs` y `bulk.rs`).
- Interfaz: 46 pruebas de vitest superadas (9 nuevas).
- `e2e/phase9.mjs`: 31 comprobaciones superadas en X11 y 31 en Wayland.
- Regresión E2E completa con el binario final, todas las baterías superadas:

| Batería | X11 (Xvfb) | Wayland (Weston) |
|---|---|---|
| smoke | 17 | 17 |
| connections | 18 | 18 |
| terminal | 67 | 67 |
| transfer | 29 | 29 |
| transfer5b | 16 | 16 |
| phase7 (accesibilidad, idiomas, ajustes) | 95 | 79 (sin el recorrido con Tab: un compositor sin pantalla no da foco de teclado) |
| monitor e historial | 33 | 33 |
| security (21 sondas desde la WebView) | 21 | 21 |
| phase9 | 31 | 31 |
| **Total** | **327** | **311** |

- Análisis estático: `clippy` y `eslint` sin avisos; `cargo fmt` correcto.

**33.1 Cambio de nombre a WorkShell (0.11.0).** Todo se ha vuelto a ejecutar con el binario y el paquete `workshell`:

| Prueba | Resultado |
|---|---|
| `cargo test --workspace` con los servidores reales | 303 superadas, 0 fallidas (incluye 7 de `migration.rs`, 1 de rutas y `tests_rename`: datos completos de SSH Manager migrados y abiertos con la misma contraseña maestra) |
| vitest, tsc, eslint, clippy, cargo fmt | 46/46; sin errores ni avisos |
| E2E X11, batería completa | 327 comprobaciones superadas |
| E2E Wayland, batería completa | 311 comprobaciones superadas |
| Paquete `workshell_0.11.0_amd64.deb` | lintian y `desktop-file-validate` sin errores ni avisos; una sola categoría principal en el menú |
| Instalación limpia (contenedor Ubuntu 24.04) | Correcta: binario, menú, icono, permisos, registro, desinstalación |
| Actualización desde SSH Manager 0.10.0, 0.9.1 y 0.3.0 | `ssh-manager` retirado, una sola entrada de menú; carpetas movidas con enlaces, base renombrada, una sola base; conexiones, grupos, favoritos, port knocking, contraseña guardada (terminal abierto sin preguntar), ajustes, preferencias e historial conservados; desinstalar, reinstalar y purgar no borran datos |

# 34. Limitaciones conocidas y aspectos no validados

- **Identificador provisional:** `com.sergioalfaro.workshell` está pendiente de confirmación (Q-09). Cambiarlo más adelante no afecta a los datos.
- **Vuelta a SSH Manager:** exige renombrar `workshell.db` a mano (apartado 8.1 y guía de migración).
- **Migración con SSH Manager abierto:** se aplaza automáticamente; no se ha probado con las dos aplicaciones usando la misma base a la vez (ya era posible antes con dos instancias, y no se recomienda).

- **Plataformas:** validado solo en Ubuntu 24.04 (X11 con Xvfb y Wayland con Weston). Debian 13, Ubuntu 26.04 y los escritorios GNOME, KDE Plasma y Xfce reales siguen pendientes (`docs/VALIDACION_EXTERNA.md`).
- **Port knocking:**
  - solo se llama a la primera dirección resuelta;
  - no se admite junto con un servidor de salto en la misma conexión;
  - no se ha probado con implementaciones distintas de `knockd` (por ejemplo, fwknop con paquetes firmados, que **no está soportado**);
  - la prueba manual solo comprueba que el puerto se abre.
- **Cancelación de comandos:** que el proceso remoto termine depende del servidor. Se comprobó con OpenSSH 9.x; otros servidores pueden ignorar la señal y el proceso seguiría en marcha.
- **Comandos interactivos:** no hay terminal; los comandos que piden datos (por ejemplo, `sudo` con contraseña) fallan o esperan hasta el límite de tiempo.
- **Salida:** se limita a 256 KiB por flujo y servidor.
- **Persistencia:** los resultados de comandos masivos se pierden al cerrar la aplicación.
- **Rutas remotas de descarga:** se escriben a mano (no hay explorador remoto en esta pestaña) y deben ser iguales en todos los servidores.
- **Detector de comandos destructivos:** es una lista de patrones. Puede no reconocer formas poco habituales, por lo que el aviso no sustituye a revisar el comando.
- **Publicación:** no se ha publicado ninguna versión ni se ha creado ningún lanzamiento. Siguen pendientes el correo del mantenedor y la URL del repositorio (Q-07).

# 35. Solución de problemas

| Síntoma | Causa probable | Qué hacer |
|---|---|---|
| «El port knocking no abrió el puerto SSH» | Secuencia, protocolos u orden incorrectos; servidor lento; un cortafuegos intermedio filtra los puertos | Revisa la secuencia con el administrador; usa **Probar la secuencia**; sube la espera o la pausa |
| «No se han podido enviar las llamadas…» | Sin red o sin ruta hacia el servidor | Comprueba la red; prueba un `ping` o un `nc` al servidor |
| No se puede guardar el port knocking | La conexión usa un servidor de salto | Configúralo en la conexión del servidor de salto |
| El botón de ejecutar está desactivado | Falta escribir el número de servidores | Escribe exactamente el número indicado |
| Un servidor queda en Error sin código | No se pudo conectar (apagado, clave rechazada, autenticación) | Mira el mensaje bajo el servidor; prueba la conexión desde Conexiones |
| Error «tiempo máximo alcanzado» | El comando tardó más del límite | Aumenta el tiempo máximo por servidor |
| `sudo: a terminal is required…` en la salida de errores | `sudo` pide contraseña y no hay terminal | Usa un usuario con los permisos necesarios o configura `sudo` en el servidor |
| Envío SFTP con «Este servidor no ofrece SFTP» | Servidor sin SFTP y protocolo fijo | Repite el envío eligiendo SCP |
| No aparecen los resultados anteriores | Se cerró o bloqueó la aplicación | Es lo esperado: los resultados viven en memoria |

# 36. Preguntas frecuentes

**¿El port knocking hace más segura la conexión?** Oculta el puerto SSH a quien no conoce la secuencia, pero la seguridad real sigue dependiendo de la clave del servidor y de la autenticación, que WorkShell verifica siempre.

**¿Se guarda mi secuencia en algún archivo legible?** No. Va dentro de la base de datos cifrada y no se exporta.

**¿Puedo ejecutar un comando en 200 servidores?** Sí, hasta 500 por operación, con un máximo de 16 a la vez.

**¿Qué pasa si un servidor falla?** Ese servidor queda en Error con su motivo; los demás siguen. Después puedes reintentar solo los fallidos.

**¿Se guarda el comando que ejecuto?** En la actividad, no. En el historial de órdenes (cifrado) solo si lo has activado en Ajustes y el comando no parece contener un secreto. Si empiezas el comando con un espacio, no se guarda.

**¿Las operaciones masivas usan sudo?** Nunca lo añaden. Si escribes `sudo`, aparece un aviso y se pide la confirmación escrita.

**¿Puedo seguir usando la aplicación mientras se ejecuta una operación masiva?** Sí. La operación sigue en segundo plano aunque cambies de sección; sus transferencias aparecen también en la cola.

# 37. Glosario

| Término | Definición |
|---|---|
| Argon2id | Función que convierte la contraseña maestra en una clave, diseñada para ser costosa de atacar |
| Bóveda | Conjunto cifrado de datos de la aplicación, que se abre con la contraseña maestra |
| Canal `exec` | Canal SSH que ejecuta un único comando sin terminal |
| Código de salida | Número que devuelve un comando al terminar; 0 significa éxito |
| Concurrencia | Número de servidores atendidos a la vez |
| Grupo sensible | Grupo marcado para pedir confirmaciones reforzadas (por ejemplo, Producción) |
| Huella (fingerprint) | Resumen SHA256 de la clave de un servidor, para identificarlo |
| knockd | Servicio de Linux que abre puertos del cortafuegos al recibir una secuencia de llamadas |
| Known hosts | Lista de claves de servidor aceptadas |
| Operación masiva | Comando, envío o descarga aplicado a varios servidores a la vez |
| Port knocking | Técnica que abre el puerto SSH solo tras una secuencia secreta de llamadas a otros puertos |
| ProxyJump / servidor de salto | Servidor intermedio a través del cual se llega a otro |
| SCP | Protocolo de copia de archivos sobre SSH, más antiguo que SFTP |
| SFTP | Protocolo de transferencia y gestión de archivos sobre SSH |
| SIGTERM | Señal que pide a un proceso que termine |
| SQLCipher | Variante de SQLite que cifra la base de datos completa |
| stdout / stderr | Salida estándar y salida de errores de un comando |
| Tauri | Marco para aplicaciones de escritorio con interfaz web y núcleo en Rust |
| UDP / TCP | Protocolos de red: UDP envía datagramas sin conexión; TCP establece conexiones |
| WCAG | Pautas de accesibilidad para contenido web |
