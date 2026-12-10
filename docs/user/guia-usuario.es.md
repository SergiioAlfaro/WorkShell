# WorkShell — Guía de usuario

WorkShell reúne tus servidores SSH en un solo sitio. Con él puedes:

- abrir terminales reales en tus servidores;
- transferir archivos con SFTP o SCP;
- ver el procesador, la memoria y los discos de un servidor sin instalar nada en él.

Todo lo que guarda va cifrado con una contraseña maestra que solo conoces tú.

WorkShell es software libre, publicado bajo la Licencia Pública General de GNU, versión 3 o posterior.

**Contenido:**

1. [Instalación](#1-instalación)
2. [Primer arranque](#2-primer-arranque)
3. [Conexiones](#3-conexiones)
4. [Autenticación](#4-autenticación)
5. [Gestión de claves SSH](#5-gestión-de-claves-ssh)
6. [Terminal](#6-terminal)
7. [Transferencia de archivos (SFTP y SCP)](#7-transferencia-de-archivos-sftp-y-scp)
8. [Monitor remoto](#8-monitor-remoto)
9. [Port knocking](#9-port-knocking)
10. [Operaciones masivas](#10-operaciones-masivas)
11. [Historial](#11-historial)
12. [Copias de seguridad y tus datos](#12-copias-de-seguridad-y-tus-datos)
13. [Seguridad](#13-seguridad)
14. [Solución de problemas](#14-solución-de-problemas)

## 1. Instalación

**Sistemas compatibles:** Debian 12 y 13, Ubuntu 24.04 y 26.04 (amd64), con escritorio GNOME, KDE Plasma, Xfce o similar, en Wayland o X11.

```sh
sudo apt install ./workshell_<versión>_amd64.deb
```

`apt` instala las bibliotecas que necesita (WebKitGTK 4.1, GTK 3). WorkShell lleva su propio motor SSH y no necesita la orden `ssh`. Aun así, conviene instalar `openssh-client` para tener `ssh-keygen` y `ssh-add` (§5).

Ábrelo desde el menú de aplicaciones (**WorkShell**, en Internet/Red) o con `workshell`. Ejecútalo con tu usuario habitual: no arranca como root.

| Para… | Haz esto |
|---|---|
| Actualizar | Instala el nuevo `.deb` del mismo modo. Tus datos se conservan y se migran solos; antes de cada migración se hace una copia de la base de datos. |
| Venir de SSH Manager | WorkShell se llamaba SSH Manager hasta la versión 0.10.0. Instala `workshell_<versión>_amd64.deb`: retira el paquete `ssh-manager` y, al primer arranque, hereda tus datos (las carpetas `ssh-manager` pasan a llamarse `workshell` y quedan enlaces con el nombre antiguo). No se copia ni se borra nada; tu contraseña maestra sigue siendo la misma. Detalles: `docs/fase10/MIGRACION_WORKSHELL.md`. |
| Desinstalar | Ejecuta `sudo apt remove workshell` (o `purge`). Tus datos siguen en tu carpeta personal (§10) hasta que los borres. |

## 2. Primer arranque

1. Elige el idioma. Los ocho idiomas (inglés, español, catalán, gallego, euskera, francés, italiano y portugués) cubren toda la interfaz. Puedes cambiarlo después en Ajustes → General.
2. Lee cómo se protegen tus datos.
3. Crea una **contraseña maestra** de al menos 12 caracteres. Una frase de cuatro o más palabras sin relación entre sí funciona muy bien; el indicador de robustez te ayuda.

> **La contraseña maestra no se puede recuperar.** Nadie, ni siquiera quien desarrolla la aplicación, puede abrir tus datos sin ella. Si la olvidas, la única salida es restablecer la aplicación, lo que borra sus datos. Tu carpeta `~/.ssh` nunca se toca.

**Bloqueo:**

- La aplicación se bloquea sola tras 10 minutos sin actividad. Puedes cambiarlo o desactivarlo en Ajustes → Seguridad.
- Bloquéala tú con **Ctrl+L** o con el botón **Bloquear**.
- Mientras está bloqueada, las sesiones SSH y las transferencias siguen funcionando, pero su contenido se oculta. Si lo prefieres, las sesiones pueden cerrarse al bloquear (Ajustes → Seguridad).

**Cambiar la contraseña maestra:** Ajustes → Seguridad → Cambiar la contraseña maestra. Las contraseñas guardadas, las frases de paso y el historial se conservan; solo se vuelve a proteger la clave que los cifra.

## 3. Conexiones

**Nueva conexión:** Conexiones → Nueva conexión. Indica un nombre, el servidor (dirección IP o dominio), el puerto (22 por defecto) y el usuario. Después elige la autenticación (§4).

**Importar `~/.ssh/config`:**

- Conexiones → Importar `~/.ssh/config` lee tu archivo y te deja elegir qué hosts añadir.
- Tu archivo solo se lee, nunca se modifica.
- Se omiten los hosts con comodines (`*`, `?`) y los bloques `Match`. Las opciones no admitidas se listan con su número de línea.
- `ForwardAgent yes` no se aplica: WorkShell nunca reenvía tu agente.

**Grupos y favoritos:**

- Organiza los servidores en grupos de colores y marca con una estrella los que más uses. Los favoritos aparecen en el Panel.
- Marca un grupo como **sensible** (por ejemplo, producción): borrar sus servidores o sus archivos remotos exigirá escribir el nombre del servidor, y sus pestañas de terminal llevarán un aviso.

**Probar una conexión:** **Probar** comprueba cada paso sin abrir sesión: resolución del nombre, red, identidad del servidor, host de salto, autenticación y disponibilidad de SFTP/SCP.

**Host de salto (ProxyJump):** una conexión puede pasar por otra conexión guardada. Se verifica la identidad de cada salto.

**Opciones avanzadas:** tiempo de espera, intervalo de keepalive, compresión y algoritmos antiguos (SHA-1). Usa estos últimos solo para servidores muy viejos; aparece un aviso.

### Identidad del servidor (claves de host)

La primera vez que te conectas a un servidor, WorkShell muestra su **huella**. Compárala con la que te dé quien administra el servidor, o con la salida de `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` en el propio servidor. Acepta solo si coinciden.

- **Aceptar solo esta vez** confía en la clave solo para esta sesión.
- **Aceptar y recordar** la guarda. También puedes añadirla a tu `~/.ssh/known_hosts`, para que el `ssh` del sistema también confíe en ella.

WorkShell lee además el `known_hosts` del sistema y tu `~/.ssh/known_hosts`, incluidos los nombres cifrados.

Si un servidor conocido presenta **otra clave**, la conexión se detiene y no se envía nada. Pasa tras una reinstalación, pero también puede significar que alguien está interceptando la conexión. Si tienes la certeza de que el cambio es legítimo:

- si la clave la guardó WorkShell: borra la antigua en Ajustes → Hosts conocidos;
- si está en tu `~/.ssh/known_hosts`: ejecuta `ssh-keygen -R <servidor>`.

Después vuelve a conectarte. Las claves marcadas como `@revoked` se rechazan siempre.

## 4. Autenticación

Una conexión puede tener varios métodos, que se prueban en el orden que elijas hasta que uno funciona.

| Método | Cómo funciona | Cuándo usarlo |
|---|---|---|
| **Agente SSH** (recomendado) | Usa las claves cargadas en tu agente (`ssh-add`, Llavero de GNOME, KeePassXC…); la clave privada nunca sale del agente | Siempre que tengas agente: WorkShell no guarda ningún secreto |
| **Clave privada** | Lee el archivo de clave que elijas al conectar; pide su frase de paso si la tiene | Claves que no están en un agente |
| **Contraseña** | La contraseña del servidor | Servidores sin acceso por clave |
| **Interactiva por teclado** | Muestra las preguntas del servidor (contraseña, código de un solo uso…) | Accesos con doble factor |

- **Guardar secretos:**
  - Las contraseñas y frases de paso solo se guardan si marcas la casilla, y siempre cifradas.
  - Si no se guardan, WorkShell las pide en cada conexión.
  - Los secretos guardados nunca llegan a la interfaz; la conexión solo indica «guardada».
- **Fallos repetidos:** tras tres accesos fallidos al mismo servidor en cinco minutos, WorkShell pregunta antes de reintentar. Muchos servidores bloquean una dirección tras varios fallos (fail2ban).

## 5. Gestión de claves SSH

WorkShell **nunca crea, copia, convierte ni modifica tus claves**: solo lee el archivo de clave que elijas, al conectar. Gestiónalas con las herramientas estándar de OpenSSH (paquete `openssh-client`).

**Claves admitidas:** Ed25519 (recomendada), ECDSA y RSA (el servidor debe aceptar `rsa-sha2-256` o `rsa-sha2-512`), en formato OpenSSH o PEM, con o sin frase de paso. No se admiten los archivos `.ppk` de PuTTY: conviértelos con `puttygen clave.ppk -O private-openssh -o clave`.

| Tarea | Orden |
|---|---|
| Crear una clave con frase de paso | `ssh-keygen -t ed25519 -C "tu@equipo"` |
| Instalar la clave pública en un servidor | `ssh-copy-id -i ~/.ssh/id_ed25519.pub usuario@servidor` |
| Proteger la clave privada | `chmod 600 ~/.ssh/id_ed25519` (WorkShell no usa archivos que no puede leer y te muestra el motivo) |
| Cargar la clave en el agente para esta sesión | `ssh-add ~/.ssh/id_ed25519`, y elige «Agente SSH» en la conexión |
| Ver las claves del agente | `ssh-add -l` |
| Cambiar la frase de paso de una clave | `ssh-keygen -p -f ~/.ssh/id_ed25519` (y actualízala en la conexión si la tenías guardada) |
| Ver la huella de una clave | `ssh-keygen -lf ~/.ssh/id_ed25519.pub` |

## 6. Terminal

Abre una terminal desde una conexión (**Abrir terminal**, o doble clic en la lista). Cada terminal es una pestaña; la pestaña y la cabecera indican siempre en qué servidor estás, y los servidores sensibles llevan un aviso.

| Acción | Teclas |
|---|---|
| Nueva terminal en el mismo servidor | Ctrl+Mayús+T |
| Cerrar la terminal | Ctrl+Mayús+W (o Supr sobre la pestaña con el foco) |
| Terminal siguiente / anterior | Ctrl+Tab / Ctrl+Mayús+Tab (o ←/→ sobre las pestañas) |
| Renombrar la pestaña | F2 sobre la pestaña, o doble clic |
| Copiar / pegar | Ctrl+Mayús+C / Ctrl+Mayús+V |
| Buscar | Ctrl+Mayús+F |
| Bloquear, incluso desde una terminal | Ctrl+Mayús+L |

- **Atajos de teclado:** los atajos con solo Ctrl (Ctrl+C, Ctrl+D, Ctrl+L…) van al servidor, como en cualquier terminal.
- **Pegar:** pegar varias líneas pide confirmación antes, porque cada línea podría ejecutarse como una orden.
- **Enlaces:** se abren en el navegador solo tras confirmarlo, y solo `http`/`https`.
- **Reconectar:** si la conexión se corta, **Reconectar** abre un shell nuevo en el mismo servidor.
- **Apariencia:** tipo de letra, tamaño, cursor, colores y líneas de historial están en Ajustes → Terminal. La entrada «Archivos de este servidor» del menú contextual abre la transferencia de archivos en ese servidor.

## 7. Transferencia de archivos (SFTP y SCP)

El panel izquierdo muestra tu equipo y el derecho el servidor elegido.

**Mover archivos:** copia entre los paneles con **Subir**/**Descargar**, con **F5** o arrastrando de un panel a otro.

**Otras teclas:**

| Tecla | Acción |
|---|---|
| F2 | Renombrar |
| F7 | Nueva carpeta |
| Supr | Borrar (siempre pregunta antes) |
| Intro | Abrir la carpeta |
| Retroceso | Carpeta superior |
| Ctrl+A | Seleccionarlo todo |

- **Conflictos:** no se sobrescribe nada sin preguntar. Para cada archivo eliges reemplazar, omitir o conservar ambos, y puedes aplicarlo al resto.
- **La cola:**
  - Sigue funcionando mientras usas otras pantallas. Hasta 3 transferencias a la vez (Ajustes → Transferencia de archivos).
  - Las transferencias cortadas por una pérdida de conexión se reintentan solas, hasta 3 veces.
  - Las que se cortaron al cerrar la aplicación se pueden reanudar.
- **Lo que no se copia:**
  - No se siguen los enlaces simbólicos y se omiten los archivos especiales.
  - Los archivos descargados nunca conservan los bits setuid/setgid.
  - El detalle de cada transferencia indica lo omitido y por qué.
- **Borrar:** lo que borras en tu equipo va a la papelera si está disponible. Lo que borras en el servidor se borra definitivamente, y siempre pregunta antes.
- **SFTP o SCP:**
  - SFTP es lo recomendado y la opción por defecto.
  - Elige SCP en las opciones avanzadas de la conexión para servidores sin SFTP.
  - Sin SFTP no se puede navegar por las carpetas: escribes la carpeta de destino o las rutas que quieres descargar (**modo solo SCP**).

## 8. Monitor remoto

El Monitor remoto muestra procesador, memoria, swap, discos, tiempo encendido y carga de los servidores a los que estás conectado.

- **Sin instalar nada:** lee archivos y órdenes estándar de Linux (`/proc`, `df`). Si falta algo en el servidor, junto al valor aparece el motivo.
- **Actualización:** cada 5 segundos por defecto (Ajustes → Monitor e historial, de 2 a 60 s). Se pausa mientras la pantalla está oculta o la aplicación bloqueada.
- **Panel:** muestra la última medida de cada servidor.
- **Sistemas admitidos:** solo servidores Linux.

## 9. Port knocking

Algunos servidores mantienen SSH cerrado hasta que reciben una secuencia secreta de intentos de conexión en otros puertos («llamadas»). WorkShell puede enviarla antes de conectar.

**Configurarlo:** edita la conexión y abre la pestaña **Port knocking**.

1. Marca *Enviar una secuencia de llamadas antes de conectar*.
2. Añade los puertos en orden y elige TCP o UDP para cada uno (máximo 16). Ejemplo: TCP 7000, UDP 8000, TCP 9000.
3. Ajusta, si hace falta: pausa entre llamadas (200 ms por defecto), espera del puerto SSH (3000 ms), reintentos de la secuencia completa (2) y pausa entre reintentos (2000 ms).
4. Pulsa **Probar la secuencia**: la envía y comprueba si el puerto SSH se abre, sin iniciar sesión. Un puerto abierto no garantiza que SSH funcione; usa **Probar** en la conexión para comprobarlo todo.

**Al conectar:** la prueba de conexión y el progreso muestran el paso *Port knocking* con el intento en curso. Si el puerto no se abre tras todos los intentos, verás «El port knocking no abrió el puerto SSH» y no se intenta ninguna conexión SSH. La verificación de la clave del servidor y la autenticación siguen igual que siempre.

**Límites:**
- No se puede combinar con un servidor de salto (las llamadas saldrían de tu equipo, no del salto). Configúralo en el propio servidor de salto.
- Las llamadas se envían solo a la primera dirección del servidor y solo a los puertos configurados. WorkShell nunca cambia el cortafuegos del servidor.
- La secuencia se guarda cifrada. No aparece en el historial, en los registros ni al exportar conexiones.

## 10. Operaciones masivas

La sección **Operaciones masivas** (Ctrl+7) ejecuta un comando, envía archivos o descarga archivos en varios servidores a la vez.

**1. Elige los servidores.** Marca grupos completos, servidores sueltos o ambos; desmarca un servidor de un grupo para excluirlo. El resumen indica cuántos hay. Seleccionar no ejecuta nada.

**2. Prepara la operación.**
- *Comandos:* escribe el comando, cuántos servidores a la vez (1–16, 4 por defecto) y el tiempo máximo por servidor (600 s). Se ejecuta con el usuario de cada conexión, sin terminal; WorkShell nunca añade `sudo`. Un aviso rojo marca los comandos que parecen destructivos.
- *Enviar archivos:* una ruta local absoluta por línea (o **Añadir archivos…** / **Añadir carpetas…**), carpeta de destino común y, si quieres, otra distinta para algunos servidores.
- *Descargar archivos:* rutas remotas, iguales en todos los servidores, y una carpeta local. Cada servidor recibe su propia subcarpeta con el nombre de la conexión.
- En envíos y descargas eliges el protocolo (SFTP o SCP, sin cambio automático) y qué hacer si un archivo existe: omitirlo, sobrescribirlo o conservar ambos.

**3. Confirma.** El diálogo muestra el comando exacto (o los elementos y destinos) y la lista de servidores. Si el comando parece destructivo o pide privilegios, o hay servidores de un grupo sensible o que conectan como `root`, debes escribir el número de servidores.

**4. Sigue el resultado.** Cada servidor tiene su estado (Pendiente, Conectando, En ejecución, Completado, Error, Cancelado) y, para comandos, su salida estándar, su salida de errores, el código de salida y la duración. Un comando solo cuenta como completado si termina con código 0. **Cancelar** detiene los servidores en curso y los que esperan. **Reintentar fallidos** prepara una nueva ejecución solo con esos servidores, que vuelves a confirmar.

**Qué se guarda:** los resultados solo se conservan hasta cerrar o bloquear la aplicación (al bloquear se cancelan los comandos en curso). El historial registra recuentos y códigos de salida, nunca el comando ni su salida. Si el historial de órdenes está activado, el comando se guarda cifrado, salvo que parezca contener una contraseña o empiece por un espacio.

## 11. Historial

El Historial registra cada conexión, transferencia y evento de seguridad:

- con búsqueda (servidor, ruta, nombre de archivo, código de error) y filtros por fecha, categoría y resultado;
- con exportación a CSV o JSON, y borrado selectivo.

Nunca aparecen contraseñas ni claves.

El **historial de órdenes** está desactivado por defecto (Ajustes → Monitor e historial):

- Guarda, cifradas, las líneas que escribes en las terminales, para poder buscarlas después.
- Es aproximado: no se guarda nada dentro de programas a pantalla completa, ni cuando lo que escribes no se muestra (contraseñas).
- Exportarlo exige marcar una casilla aparte.

## 12. Copias de seguridad y tus datos

| Qué | Dónde |
|---|---|
| Base de datos cifrada, material de clave, claves de host aceptadas | `~/.local/share/workshell/` |
| Registros (sin secretos ni contenido de terminales) | `~/.local/state/workshell/logs/` |
| Caché (se puede borrar) | `~/.cache/workshell/` |

**Copia de seguridad:** Ajustes → Datos en este equipo → Copia de seguridad cifrada. Crea una carpeta nueva con la base de datos, el material de clave y las claves de host aceptadas. Solo tu contraseña maestra la abre.

**Restaurar una copia:**

1. Cierra WorkShell.
2. Copia `workshell.db`, `vault.json` y `known_hosts` desde la carpeta de copia a `~/.local/share/workshell/`.
3. Abre WorkShell y desbloquea con la contraseña maestra que tenías cuando hiciste la copia.

**Exportar conexiones:** Ajustes → Datos en este equipo genera un JSON con tus conexiones y grupos, sin contraseñas, frases de paso ni claves. Sirve para llevarlas a otro equipo u otra herramienta.

**Borrarlo todo:** Ajustes → Seguridad → Restablecer WorkShell, o borra las tres carpetas de arriba con la aplicación cerrada.

## 13. Seguridad

- **Cifrado:**
  - La contraseña maestra pasa por Argon2id (exigente en memoria, cerca de un segundo), que deriva una clave que protege una clave de datos aleatoria.
  - La clave de datos cifra la base entera (SQLCipher) y, por separado, cada secreto guardado (XChaCha20-Poly1305).
- **Memoria:** las claves se guardan en memoria bloqueada y se borran al bloquear la aplicación. Otros programas del mismo usuario no pueden leer la memoria de la aplicación.
- **Ningún dato sale de tu equipo:** WorkShell no envía datos a ningún sitio, no tiene telemetría y solo se conecta a los servidores que eliges.
- **Claves de servidor:** las claves desconocidas se muestran siempre para confirmarlas. Una clave cambiada detiene la conexión. No hay ningún ajuste para desactivar estas comprobaciones.
- **No se instala ni se modifica nada fuera de la aplicación:**
  - No se instala nada en tus servidores.
  - Tu carpeta `~/.ssh` y la configuración SSH del sistema solo se leen.
  - La única excepción es añadir a `~/.ssh/known_hosts` una clave de servidor aceptada, y solo si lo pides.
- **Notificaciones:** nombran el servidor, nunca archivos.
- **Archivos:** los archivos de datos solo los puedes leer tú (permisos 0600, carpetas 0700). La aplicación no se ejecuta como root.

El modelo de amenazas completo está en `docs/fase1/SECURITY.md`, en el código fuente.

## 14. Solución de problemas

| Problema | Qué hacer |
|---|---|
| «WorkShell no debe ejecutarse como root» | Ábrelo con tu usuario habitual, sin `sudo`. |
| La ventana se queda en blanco o parpadea (algunos controladores NVIDIA o máquinas virtuales) | Ábrelo desde una terminal con `WEBKIT_DISABLE_DMABUF_RENDERER=1 workshell`. Si ayuda, añade la variable a tu sesión. |
| Copiar y pegar en la terminal no funciona en Wayland | La sesión necesita XWayland o un compositor con el protocolo *data-control* (GNOME y KDE traen XWayland). La aplicación muestra «No se pudo copiar». |
| Olvidé la contraseña maestra | No se puede recuperar. En la pantalla de desbloqueo elige «¿Has olvidado la contraseña maestra?» → restablecer, y vuelve a añadir tus servidores (o importa `~/.ssh/config`). |
| «La identidad del servidor ha cambiado» | Mira §3, Identidad del servidor. No aceptes nunca un cambio que no sepas explicar. |
| «La autenticación ha fallado con todos los métodos configurados» | Revisa el usuario y el método. Con claves: `chmod 600 clave` y que el servidor tenga la clave pública en `~/.ssh/authorized_keys`. Con el agente: `ssh-add -l`. |
| «¿Volver a intentar el acceso?» tras varios fallos | Han fallado tres accesos a ese servidor en cinco minutos. Revisa las credenciales antes de confirmar, o el servidor puede bloquearte un rato. |
| No se resuelve el nombre / conexión rechazada / sin respuesta | Revisa la dirección, el puerto, tu red y el cortafuegos. **Probar** muestra qué paso falla. |
| El servidor no tiene SFTP | Elige SCP en la conexión; el servidor necesita el programa `scp`. |
| El Monitor remoto muestra «No disponible» | Junto a cada valor aparece el motivo (archivo u orden que falta). Solo se admiten servidores Linux. |
| No aparecen las notificaciones | Permítelas para WorkShell en los ajustes del escritorio. Solo se muestran cuando la ventana no tiene el foco. |
| Otra cosa | Ejecuta `SSHM_LOG=debug workshell`, reproduce el problema y adjunta a tu informe el último archivo de `~/.local/state/workshell/logs/`. Los registros nunca contienen secretos. |
