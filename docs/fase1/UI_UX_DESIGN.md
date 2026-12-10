# UI_UX_DESIGN — Diseño visual y experiencia de usuario

## 1. Identidad visual

**Concepto:** «consola nocturna morada». Una herramienta técnica, sobria y precisa, donde el morado marca la acción y el contexto activo, y el resto de la interfaz queda en neutros fríos para no competir con el contenido (terminales, listados).

### 1.1 Paleta

Morado como color principal. **No se usa verde como tema ni existe un tema verde.**

| Token | Claro | Oscuro | Uso |
|-------|-------|--------|-----|
| `primary` | #7C3AED | #A78BFA | Botón principal, selección, foco, pestaña activa |
| `primary-strong` | #6D28D9 | #C4B5FD | Hover / pulsado |
| `primary-subtle` | #F3EEFF | #2A1F45 | Fondos de elementos seleccionados |
| `bg` | #FAFAFC | #0F0D16 | Fondo de la aplicación |
| `surface` | #FFFFFF | #17141F | Tarjetas, paneles |
| `surface-raised` | #FFFFFF | #1F1B2B | Diálogos, menús |
| `border` | #E4E1EC | #2C2738 | Separadores |
| `text` | #1A1625 | #ECEAF2 | Texto principal |
| `text-muted` | #5E5870 | #A09AB2 | Texto secundario |
| `info` | #2563EB | #60A5FA | Información, «en curso» |
| `success` | #0E7490 | #22D3EE | Conectado, completado (cian, aprobado en Q-05; #0E7490 en claro para contraste AA) |
| `warning` | #B45309 | #FBBF24 | Avisos, host desconocido |
| `danger` | #DC2626 | #F87171 | Errores, clave de host cambiada, borrar |

**Color de éxito:** **cian** para «conectado/completado», aprobado (Q-05). En todos los casos el estado lleva además icono y texto, así que el color nunca es el único indicador.

Los valores definitivos se validarán con una herramienta de contraste (WCAG 2.2 AA: 4,5:1 para texto normal, 3:1 para componentes) en la Fase 2.

**Colores de grupo:** paleta cerrada de 10 tonos (morado, índigo, azul, cian, rosa, rojo, naranja, ámbar, pizarra, fucsia) con variantes para cada tema; sin verdes. El usuario elige de la paleta, no un hexadecimal libre, para garantizar el contraste.

### 1.2 Tipografía

| Uso | Fuente | Notas |
|-----|--------|-------|
| Interfaz | Inter (empaquetada) con respaldo a la fuente sans del sistema | Cifras tabulares en tablas y progresos |
| Terminal y rutas | JetBrains Mono (empaquetada) con respaldo a monospace del sistema | Configurable en Ajustes |

Las fuentes se empaquetan en la aplicación (sin CDN) y se incluyen sus licencias (OFL).

Escala: 12 / 13 / 14 (base) / 16 / 20 / 24 px. Densidad media; opción «compacta» en Ajustes.

### 1.3 Iconografía y movimiento

- Lucide para toda la iconografía, trazo 1,75 px, tamaños 16 y 20.
- Animaciones de 120–200 ms, curvas suaves, solo en transiciones de estado (abrir panel, aparecer toast). Se respeta `prefers-reduced-motion`.
- Indicadores de estado de sesión: punto + icono + texto.

## 2. Estructura de navegación

### 2.1 Propuesta

Se mantiene tu estructura con dos ajustes (pendientes de aprobación, Q-06):

| Sección | Cambio propuesto | Motivo |
|---------|------------------|--------|
| Dashboard | — | |
| Connections | Incluye la gestión de **grupos** como panel lateral filtrable | Los grupos se usan casi siempre mientras se miran las conexiones; evita saltar entre dos secciones |
| File Transfer | — | |
| Terminal | — | |
| Remote Monitor | — | |
| History | — | |
| Groups | Se mantiene como acceso directo que abre Connections con el panel de grupos en modo edición | Conserva el punto de entrada pedido sin duplicar pantallas |
| Settings | Incluye *Seguridad → Hosts conocidos* | Necesario para RF-SEC-09 |
| Help / About | Se mueve al pie de la sidebar | Uso infrecuente; libera espacio en la navegación principal |

Si prefieres la estructura original sin cambios, el diseño la admite igualmente.

### 2.2 Disposición general

```
┌──────────────────────────────────────────────────────────────────────┐
│ ▣ WorkShell                        [buscar ⌘K]        🔒  ◐  ⚙   │
├───────────┬──────────────────────────────────────────────────────────┤
│ ◧ Dashboard│                                                          │
│ ⇄ Connect. │                 PANEL CENTRAL                            │
│ ⇅ Transfer │                                                          │
│ >_ Terminal│                                                          │
│ ◔ Monitor  │                                                          │
│ ⟲ History  │                                                          │
│ ▦ Groups   │                                                          │
│            │                                                          │
│ ⚙ Settings │                                                          │
│ ? Help     │                                                          │
├───────────┴──────────────────────────────────────────────────────────┤
│ ● 3 sesiones · ⇅ 2 transferencias (45 %) · última acción: subida OK  │
└──────────────────────────────────────────────────────────────────────┘
```

- **Sidebar plegable** (a solo iconos con tooltips), recuerda su estado.
- **Barra de estado** siempre visible: sesiones activas, transferencias en curso con progreso agregado; un clic abre el panel correspondiente.
- **Paleta de comandos** (Ctrl+K): buscar servidores, conectar, abrir terminal, ir a secciones.
- **Botón de bloqueo** siempre visible en la cabecera.

## 3. Pantallas clave

### 3.1 Bienvenida y contraseña maestra (primer inicio)

Tres pasos con indicador de progreso:
1. **Bienvenida:** qué hace la app y selector de idioma.
2. **Cómo protegemos tus datos:** explicación breve y visual (contraseña → clave → caja fuerte), advertencia destacada: *«Si olvidas esta contraseña, nadie podrá recuperar las contraseñas guardadas. Las conexiones seguirán existiendo, pero tendrás que volver a introducir sus contraseñas.»*
3. **Crear contraseña:** campo + confirmación + medidor de fortaleza + casilla obligatoria «Entiendo que no hay recuperación».

### 3.2 Desbloqueo

Logo, campo de contraseña con foco automático, botón «Desbloquear», mensaje de error genérico y, si aplica, cuenta atrás del retardo. Enlace discreto «¿Olvidaste la contraseña?» que explica el restablecimiento.

### 3.3 Dashboard

Rejilla de tarjetas reordenables y ocultables:

| Tarjeta | Contenido |
|---------|-----------|
| Resumen | Servidores registrados, favoritos, conexiones activas |
| Favoritos | Lista con botones rápidos: terminal, archivos, monitor |
| Últimas conexiones | 5 últimas con resultado y hora |
| Transferencias | En curso (con progreso) y recientes |
| Errores recientes | Últimos errores con enlace al detalle |
| Estado de servidores | Favoritos con sesión activa: alcanzable, CPU/RAM de la última muestra |
| Accesos rápidos | Nueva conexión, importar config, abrir transferencias |

Estado vacío del primer uso: tarjeta grande «Crea tu primera conexión» e «Importar desde ~/.ssh/config».

### 3.4 Connections

```
┌───────────────┬───────────────────────────────────────────────────────┐
│ GRUPOS        │ [🔍 buscar…] [filtro ▾] [★] [+ Nueva] [Importar]     │
│ ● Todos  (12) ├───────────────────────────────────────────────────────┤
│ ● Laborat. (4)│ ★ web-01     admin@10.0.0.5:22   Producción  ● conect.│
│ ● Producc. (3)│   db-02      root@db.local:2222  Producción  ○        │
│ ● VMs      (5)│   debian-lab alumno@192.168.1.20 Laboratorio ○        │
│ ○ Sin grupo   │                                                       │
│ [+ grupo]     │  → al seleccionar: panel de detalle a la derecha      │
└───────────────┴───────────────────────────────────────────────────────┘
```

- Vista de lista (por defecto) y de tarjetas.
- Panel de detalle con acciones: Conectar (terminal), Archivos, Monitor, Probar, Editar, Duplicar, Eliminar.
- **Formulario de conexión** en tres pestañas: *General* (nombre, host, puerto, usuario, grupo, descripción), *Autenticación* (método con explicaciones, ruta de clave con selector de archivo, uso de agente, guardar contraseña), *Avanzado* (salto, keepalive, timeouts, protocolo de transferencia, algoritmos heredados con advertencia).
- **Probar conexión** muestra una lista de pasos con estado: Resolución DNS → TCP → Identidad del servidor → Autenticación → SFTP disponible → SCP disponible.

### 3.5 Diálogos de identidad del servidor

- **Host desconocido** (ámbar): host, puerto, tipo de clave, huella SHA-256 en monoespaciada con botón copiar, explicación de cómo comprobarla en el servidor. Botones: *Rechazar* (foco por defecto), *Aceptar una vez*, *Aceptar y recordar*; casilla «añadir también a ~/.ssh/known_hosts».
- **Clave cambiada** (rojo, pantalla completa dentro del panel): huella antigua y nueva, origen de la antigua, posibles causas, qué hacer. Sin botón para continuar.

### 3.6 Terminal

```
┌──────────────────────────────────────────────────────────────────────┐
│ [● web-01 ✕] [● db-02 ✕] [○ lab ✕] [+]                    🔍  ⋮      │
├──────────────────────────────────────────────────────────────────────┤
│▌PRODUCCIÓN · admin@web-01 (10.0.0.5)              ● conectado 00:12:31│
│ admin@web-01:~$ _                                                     │
│                                                                       │
└──────────────────────────────────────────────────────────────────────┘
```

- Cada pestaña lleva el color del grupo como franja lateral y el estado.
- Encabezado de terminal con nombre del servidor siempre visible; si el grupo es sensible, etiqueta destacada.
- Desconexión: la terminal conserva el contenido y muestra una barra «Desconectado — Reconectar».
- Pegado multilínea: diálogo que muestra el texto a pegar y el servidor destino.
- Menú contextual: copiar, pegar, seleccionar todo, buscar, limpiar, abrir archivos de este servidor.

### 3.7 File Transfer

```
┌────────────── LOCAL ───────────────┬──────── REMOTO: web-01 ● ────────┐
│ ◂ ▸ ⌂  /home/sergio/proyectos  ⟳  │ ◂ ▸ ⌂  /var/www          ⟳ SFTP│
│ Nombre        Tamaño   Modificado  │ Nombre      Tamaño  Modificado   │
│ 📁 docs        —       hoy 10:12   │ 📁 html      —      ayer 18:03   │
│ 📄 app.tar.gz  48 MB   hoy 09:55   │ 📄 index.php 3 KB   02/12/2026   │
├────────────────────────────────────┴──────────────────────────────────┤
│ COLA  ▸ app.tar.gz → /var/www   ███████░░░ 68 %  12,4 MB/s  ETA 0:02 ✕│
│       ✔ config.yml (completada)   ✖ logo.png (permiso denegado) ↻    │
└───────────────────────────────────────────────────────────────────────┘
```

- Selector de servidor en el panel remoto; el nombre del servidor aparece en la cabecera del panel y en cada elemento de la cola.
- Arrastrar entre paneles; botones «Subir →» / «← Descargar» para teclado.
- Selector de protocolo visible (SFTP/SCP) con texto de ayuda; en modo «solo SCP» el panel remoto muestra un campo de ruta y la explicación.
- **Diálogo de conflicto:** archivo existente con tamaño y fecha de ambos lados; opciones Sobrescribir / Omitir / Renombrar (sugiere `nombre (1).ext`) y «aplicar a los siguientes N conflictos».
- Eliminar remoto: diálogo con el **nombre del servidor** y la lista de elementos; en grupos sensibles, escribir el nombre del servidor.

### 3.8 Remote Monitor

Tarjetas por servidor con sesión activa: CPU (gráfico de los últimos 5 minutos), memoria (usada / disponible / total), discos (barra por sistema de archivos), uptime, SO. Cada métrica no disponible muestra «No disponible» con un icono de información que explica el motivo (p. ej. «`/proc/meminfo` no existe en este sistema»). Marca de tiempo de la última muestra; si es antigua, la tarjeta se atenúa y se indica «datos de hace X s».

### 3.9 History

Tabla con filtros (categoría, servidor, resultado, rango de fechas), búsqueda, ordenación por columnas, paginación virtual. Panel de detalle con todos los campos del evento. Acciones: exportar (CSV/JSON), limpiar (todo / anterior a fecha / por servidor) con confirmación.

### 3.10 Settings

Secciones: General (idioma, tema, inicio), Seguridad (bloqueo automático, cambiar contraseña, hosts conocidos, sesiones al bloquear, restablecer), Terminal, Transferencias, Historial, Notificaciones, Datos locales, Acerca de.

## 4. Patrones de interacción

| Patrón | Regla |
|--------|-------|
| Confirmaciones | Solo para acciones destructivas o irreversibles; el botón destructivo nunca tiene el foco por defecto |
| Contexto de servidor | Todo diálogo que actúe sobre un servidor muestra su nombre y color |
| Errores | Título claro + causa + acción sugerida + «detalles técnicos» plegable con el código |
| Toasts | Para resultados de operaciones; los errores persisten hasta cerrarlos |
| Estados vacíos | Siempre con explicación y acción principal |
| Carga | Esqueletos para listados; nunca bloquear toda la ventana |
| Deshacer | Para operaciones locales reversibles (mover a la papelera) |

## 5. Atajos de teclado

| Atajo | Acción |
|-------|--------|
| Ctrl+K | Paleta de comandos |
| Ctrl+L | Bloquear la aplicación |
| Ctrl+N | Nueva conexión |
| Ctrl+Shift+T | Nueva terminal (servidor seleccionado) |
| Ctrl+Shift+W | Cerrar pestaña de terminal |
| Ctrl+Tab / Ctrl+Shift+Tab | Pestaña siguiente / anterior |
| Ctrl+Shift+C / Ctrl+Shift+V | Copiar / pegar en terminal |
| Ctrl+Shift+F | Buscar en terminal |
| Ctrl+1 … Ctrl+8 | Ir a sección (Operaciones masivas, Ctrl+7, desde la Fase 9) |
| F5 | Refrescar panel de archivos |
| F2 | Renombrar |
| Supr | Eliminar (con confirmación) |
| Ctrl+B | Plegar/desplegar sidebar |
| F1 | Ayuda y atajos |

Dentro de la terminal, los atajos de la aplicación que chocan con programas de consola (Ctrl+L, Ctrl+N, Ctrl+B, Ctrl+K) **no se capturan**: se envían al servidor. La lista exacta se validará en la Fase 4.

## 6. Accesibilidad

- WCAG 2.2 AA: contraste, foco visible (anillo morado de 2 px), navegación completa por teclado, orden lógico de tabulación.
- Roles y etiquetas ARIA en componentes propios; diálogos con captura de foco.
- Tamaño de texto escalable (90–130 %) desde Ajustes.
- Lectores de pantalla: se activará el modo de accesibilidad de xterm.js para la terminal.
- Nada se comunica solo por color.

## 7. Internacionalización

| Aspecto | Decisión |
|---------|----------|
| Biblioteca | i18next + react-i18next |
| Organización | Un archivo por idioma y espacio de nombres (`common`, `connections`, `terminal`, `transfer`, `monitor`, `history`, `settings`, `security`, `errors`) |
| Idioma base | Inglés (`en`); claves semánticas (`connections.form.host.label`), nunca la frase en inglés como clave |
| Orden de idiomas | en, es, ca, gl, eu, fr, it, pt |
| Plurales | Reglas CLDR de i18next (euskera, catalán, etc. incluidos) |
| Fechas, números, tamaños | `Intl.DateTimeFormat`, `Intl.NumberFormat`, formateador propio de bytes con unidades IEC (KiB, MiB) |
| Errores | El backend envía códigos; el frontend los traduce en el espacio `errors` |
| Control de calidad | Comprobación automática de claves faltantes/sobrantes en CI; linter que prohíbe literales de texto en JSX |
| Longitud | Diseño probado con textos un 40 % más largos que el inglés (euskera, francés y gallego suelen alargarse) |
| Selección | Detección del idioma del sistema en el primer inicio; cambiable en todo momento sin reiniciar |
| Pendiente | Revisión por hablantes nativos de ca, gl, eu, fr, it, pt antes de la v1 (R-10) |

## 8. Resoluciones

- Mínimo soportado: 1024×640. Por debajo de 1280 px de ancho la sidebar se pliega automáticamente y File Transfer apila los paneles con pestañas.
- HiDPI: iconos vectoriales, sin mapas de bits en la interfaz salvo el logo.
