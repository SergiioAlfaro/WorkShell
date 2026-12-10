# DEVELOPMENT_ROADMAP — Hoja de ruta por fases

## 1. Cambios propuestos respecto a la división original

Se mantienen las 8 fases y su orden. Los ajustes son de contenido, no de estructura:

| Cambio | Motivo |
|--------|--------|
| **Infraestructura de pruebas** (servidores SSH de prueba en contenedores, CI, auditoría de dependencias) pasa a la **Fase 2** | Las fases 3–6 necesitan servidores de prueba desde el primer día; montarlos al final (Fase 8) obligaría a probar a mano |
| **Núcleo del historial de actividad** (servicio y tabla) pasa a la **Fase 2**; la interfaz de History sigue en la Fase 6 | Todos los módulos generan eventos; si el servicio no existe desde el principio habría que reabrir cada módulo |
| **Dashboard**, que no figuraba en ninguna fase: esqueleto en la Fase 2, completo en la Fase 7 | Solo puede completarse cuando existen los datos de los demás módulos |
| **Spike técnico** de una semana al inicio de la Fase 3 sobre russh (ProxyJump, agente, known_hosts, rendimiento SFTP) | Valida la decisión de mayor riesgo (ADR-02) antes de construir encima |
| **Groups** se mantiene en la Fase 3; **verificación de hosts** incluye la pantalla de gestión de hosts conocidos | Requisito RF-SEC-09 |
| **Fase 5** se divide en 5a (explorador y SFTP) y 5b (SCP, cola robusta, conflictos avanzados) con revisión intermedia | Es la fase más grande y la funcionalidad principal; una revisión a mitad reduce el riesgo |
| Traducciones: **en y es** desde la Fase 2; **ca, gl, eu, fr, it, pt** en la Fase 7 | Traducir textos que todavía cambian multiplica el trabajo |
| **Empaquetado `.deb` provisional** desde la Fase 2 en CI | Detectar pronto problemas de dependencias y glibc (R-04), no en la última fase |

## 2. Vista general

```mermaid
flowchart LR
    F1[F1 Análisis] --> F2[F2 Fundación]
    F2 --> F3[F3 Conexiones<br/>+ spike russh]
    F3 --> F4[F4 Terminal]
    F4 --> F5a[F5a Explorador + SFTP]
    F5a --> F5b[F5b SCP + cola]
    F5b --> F6[F6 Monitor e historial]
    F6 --> F7[F7 Configuración y pulido]
    F7 --> F8[F8 Pruebas y distribución]
```

| Fase | Duración orientativa | Acumulado |
|------|---------------------|-----------|
| F2 Fundación | 3 semanas | 3 |
| F3 Conexiones (incluye 1 semana de spike) | 4 semanas | 7 |
| F4 Terminal | 3 semanas | 10 |
| F5a Explorador + SFTP | 4 semanas | 14 |
| F5b SCP + cola | 3 semanas | 17 |
| F6 Monitor e historial | 3 semanas | 20 |
| F7 Configuración y pulido | 4 semanas | 24 |
| F8 Pruebas y distribución | 3 semanas | 27 |

Estimación para una persona con dedicación alta y asistencia de IA; se revisará al cerrar cada fase. **Ninguna fase empieza sin tu aprobación de la anterior.**

## 3. Reglas comunes a todas las fases

Una fase solo se da por terminada si, además de sus criterios propios:

- [ ] Compila sin avisos (`clippy` en modo estricto, `tsc` estricto, linter del frontend).
- [ ] Todas las pruebas automáticas pasan en CI.
- [ ] `cargo audit`, `cargo deny` y `npm audit` sin vulnerabilidades altas o críticas sin justificar.
- [ ] Ningún texto de interfaz literal en componentes (comprobación automática).
- [ ] Prueba de «secretos marcados» (SECURITY §10) sin hallazgos.
- [ ] Documentación de `fase1/` actualizada si una decisión ha cambiado (con nueva entrada ADR).
- [ ] Informe de entrega: qué se hizo, qué se desvió, riesgos nuevos, criterios cumplidos.

---

## Fase 1 — Análisis y planificación (actual)

**Entregables:** los documentos de `fase1/`.

**Criterios de aceptación**
- [ ] Todos los documentos solicitados existen y son coherentes entre sí.
- [ ] Las preguntas abiertas de `TECHNICAL_DECISIONS.md` están respondidas.
- [ ] Aprobación explícita para iniciar la Fase 2.

---

## Fase 2 — Fundación de la aplicación

**Alcance**
- Workspace Cargo con los crates definidos en `ARCHITECTURE.md` (vacíos salvo los necesarios).
- Proyecto Tauri 2 + React + TypeScript + Tailwind + Lucide; CSP y capacidades mínimas.
- SQLite con migraciones (versión 1).
- Vault completo: creación, desbloqueo, bloqueo manual y automático, cambio de contraseña, restablecimiento, retardo por intentos fallidos.
- Pantallas: bienvenida, creación de contraseña, desbloqueo, shell con sidebar y barra de estado, Dashboard esqueleto, Ajustes (General y Seguridad).
- i18n con en y es; tema claro y oscuro.
- Sistema de errores centralizado y logs con redacción.
- Servicio de actividad (eventos de seguridad).
- Generación de tipos TypeScript desde Rust.
- CI: compilación, pruebas, auditoría, paquete `.deb` provisional.
- Entorno de pruebas: contenedores OpenSSH (ver `TESTING_STRATEGY.md`).

**Criterios de aceptación**
- [ ] Primer inicio: el asistente crea el vault; la base de datos no contiene la contraseña ni la DEK en claro (verificado por prueba).
- [ ] Contraseña incorrecta → mensaje genérico; a partir del 4.º fallo, retardo creciente que persiste tras reiniciar.
- [ ] Desbloqueo entre 0,5 y 1,5 s en el hardware de referencia (parámetros de Argon2id calibrados y documentados).
- [ ] Cambio de contraseña: un secreto de prueba cifrado antes del cambio se descifra después; la contraseña antigua deja de funcionar.
- [ ] Manipular un byte de un secreto o de la DEK envuelta en la base de datos provoca un error de integridad, nunca datos corruptos.
- [ ] Bloqueo automático tras el tiempo configurado; con la app bloqueada, cualquier comando protegido devuelve `VAULT_LOCKED` (prueba que recorre todos los comandos registrados).
- [ ] Cambio de idioma en caliente en/es y cambio de tema sin reiniciar.
- [ ] Vectores de prueba oficiales de Argon2id y XChaCha20-Poly1305 superados.
- [ ] El `.deb` provisional se instala en un contenedor limpio de Debian 13 y de Ubuntu 24.04, y la app arranca hasta la pantalla de bienvenida.
- [ ] Los logs generados por toda la batería de pruebas no contienen ningún secreto marcado.

---

## Fase 3 — Gestión de conexiones

**Alcance**
- Spike técnico russh (1 semana) con informe: ProxyJump, agente, known_hosts con nombres cifrados, teclado interactivo, rendimiento SFTP orientativo, backend criptográfico.
- CRUD de conexiones, duplicar, favoritos, búsqueda y filtros.
- Grupos completos (incluido grupo sensible).
- SessionManager: conectar, desconectar, varias sesiones, keepalive, estados.
- Autenticación: agente, clave por ruta, contraseña, teclado interactivo, secretos guardados u ocasionales.
- Verificación de host completa y pantalla de hosts conocidos.
- Probar conexión paso a paso.
- Importación de `~/.ssh/config` con vista previa e informe.
- Historial de conexiones por servidor (datos; la vista general llega en la Fase 6).

**Criterios de aceptación**
- [ ] Informe del spike aprobado; si russh no supera algún punto crítico, se propone una alternativa antes de continuar.
- [ ] Conexión correcta contra los servidores de prueba con cada método: agente, clave ed25519, clave RSA con frase de paso, contraseña, teclado interactivo.
- [ ] Host desconocido: nunca se conecta sin decisión explícita; «aceptar y recordar» escribe solo en el known_hosts propio salvo que se marque la casilla.
- [ ] Clave de host cambiada (contenedor regenerado): la conexión se aborta y no existe forma de continuar desde el diálogo.
- [ ] Entradas con nombre cifrado de `~/.ssh/known_hosts` se reconocen.
- [ ] ProxyJump a través de un contenedor bastión, verificando la clave de ambos saltos.
- [ ] 10 sesiones simultáneas a 3 servidores distintos sin bloquear la interfaz; cerrar una no afecta a las demás.
- [ ] Caída de red simulada: la sesión pasa a «desconectada» en < 30 s.
- [ ] Importación de un `~/.ssh/config` de prueba con `Include`, comodines y `Match`: se importan los `Host` concretos, se informa de lo no soportado y el archivo no cambia (hash idéntico).
- [ ] Ninguna contraseña aparece en logs, historial ni base de datos en claro.
- [ ] Eliminar un grupo deja sus conexiones «sin grupo».

---

## Fase 4 — Terminal SSH

**Alcance**
- xterm.js con complementos de ajuste, búsqueda, enlaces y Unicode.
- Canal PTY remoto, redimensionamiento, contrapresión.
- Pestañas, estados, reconexión manual, menú contextual, copiar/pegar con confirmación multilínea.

**Criterios de aceptación**
- [x] vim, nano, htop, less, tmux y mc funcionan correctamente, incluidas teclas de función, ratón y pantalla alternativa.
- [x] Colores 16/256/truecolor y Unicode (incluidos emoji y CJK de doble ancho) se ven correctamente con un script de prueba de referencia.
- [x] Redimensionar la ventana actualiza `stty size` en el servidor.
- [x] `cat` de un archivo de 50 MB: la interfaz responde (ninguna pausa > 100 ms medida) y la memoria vuelve a niveles normales al terminar.
- [x] 10 pestañas abiertas sobre 3 servidores; cada pestaña muestra siempre el servidor correcto (prueba E2E que escribe `hostname` en cada una).
- [x] Pegado multilínea pide confirmación mostrando el servidor destino.
- [x] Ctrl+C, Ctrl+D, Ctrl+Z y Ctrl+L llegan al servidor y no son capturados por la aplicación.
- [x] Una secuencia OSC 52 enviada por el servidor no modifica el portapapeles local.
- [x] Bloquear la app con terminales abiertas oculta su contenido; al desbloquear, se recuperan (si el ajuste mantiene las sesiones).

---

## Fase 5a — Explorador y SFTP

**Alcance:** panel local y remoto completos, operaciones de archivos, subida/descarga de archivos y carpetas por SFTP, arrastrar y soltar, selección múltiple, cola básica, progreso, cancelación, conflictos.

**Criterios de aceptación**
- [x] Todas las operaciones de RF-FT-02 funcionan en ambos paneles, con confirmación en los borrados mostrando el servidor.
- [x] Subida y descarga de un árbol de prueba (1 000 archivos, nombres con espacios, Unicode y caracteres especiales, archivos de 0 bytes y de 2 GiB): hashes idénticos en origen y destino.
- [x] Conflictos: nunca se sobrescribe sin decisión; «aplicar a todos» funciona.
- [x] Cancelar una transferencia deja el destino sin archivos parciales con el nombre final.
- [x] Enlaces simbólicos remotos no se siguen en descargas recursivas y se informan.
- [x] Rendimiento SFTP ≥ 70 % del de `sftp` de OpenSSH en la misma red de prueba.
- [x] Revisión intermedia con el usuario antes de la 5b.

## Fase 5b — SCP, cola robusta y errores

**Alcance:** cliente SCP (subida, descarga, recursivo), selección de protocolo, modo «solo SCP», transferencias simultáneas configurables, reintentos controlados, persistencia de la cola y estado «interrumpida», informes de resultado.

**Criterios de aceptación**
- [x] SCP contra un servidor OpenSSH con el subsistema SFTP desactivado: subida, descarga y recursivo con hashes idénticos.
- [x] Servidor sin binario `scp`: error claro `SCP_UNAVAILABLE`, sin bloqueo.
- [x] Servidor de prueba malicioso que devuelve nombres con `../` o distintos a los pedidos: la descarga se rechaza y no se escribe fuera del destino (prueba automatizada).
- [x] Corte de red a mitad: reintento automático (máx. 3) y, si falla, estado «fallida» con detalle por archivo.
- [x] Cerrar la app con transferencias activas: al reabrir aparecen como «interrumpidas» con opción de reintentar; ninguna desaparece.
- [x] 3 transferencias simultáneas a 2 servidores con progreso, velocidad y ETA coherentes.
- [x] Fuzzing del parser SCP durante al menos 1 hora sin fallos.

---

## Fase 6 — Monitorización e historial

**Alcance:** Remote Monitor completo con respaldo por métrica; vista History con búsqueda, filtros, orden, detalle, limpieza, retención y exportación; historial de comandos opcional cifrado.

**Criterios de aceptación**
- [x] Contra Debian, Ubuntu y Alpine (BusyBox) de prueba: las métricas disponibles coinciden con las del propio sistema dentro de un margen razonable (CPU ±5 puntos, memoria ±1 %).
- [x] Si se elimina un comando o archivo del contenedor, la métrica pasa a «no disponible» con motivo; nunca muestra 0 ni un valor anterior como actual.
- [x] El monitor se pausa al ocultar la vista y al bloquear la app (verificado por recuento de canales exec).
- [x] Ningún comando del monitor procede del frontend (revisión y prueba del contrato IPC).
- [x] Historial: 100 000 eventos de prueba, búsqueda y filtrado < 300 ms.
- [x] Exportación CSV/JSON sin secretos marcados; el historial de comandos no se exporta salvo petición explícita.
- [x] Desactivar el historial de comandos detiene el registro inmediatamente; «borrar historial de comandos» elimina todas las filas.
- [x] Retención: los eventos más antiguos que el límite se purgan.

---

## Fase 7 — Configuración y pulido

**Alcance:** Ajustes completos, Dashboard completo y personalizable, traducciones restantes, accesibilidad, atajos, notificaciones, gestión de datos locales, rendimiento, revisión de UX.

**Criterios de aceptación**
- [x] Los 8 idiomas sin claves faltantes; capturas de cada pantalla revisadas en euskera y francés (textos largos) sin cortes. *(Revisión nativa de ca, gl, eu, fr, it y pt pendiente.)*
- [x] Auditoría de accesibilidad (axe) sin incumplimientos AA; navegación completa con teclado verificada (automática con Tab en cada pantalla; ADR-45).
- [x] Contraste AA de todos los tokens en ambos temas (`npm run contrast`).
- [x] Objetivos de memoria y arranque de `REQUIREMENTS.md` cumplidos y medidos. *(Arranque 1,05 s; RNF-12 reformulado a < 280 MiB: 259 MiB; RNF-13: 337 MiB.)*
- [ ] Prueba de usabilidad con al menos 2 usuarios principiantes: crean una conexión y transfieren un archivo sin ayuda. *(Guion y hoja en `docs/fase7/PRUEBA_USABILIDAD.md`; la realiza el equipo.)*
- [x] Dashboard: ocultar, mostrar y reordenar tarjetas persiste tras reiniciar.

---

## Fase 8 — Pruebas y distribución

**Alcance:** pruebas E2E completas, revisión de seguridad, compatibilidad, paquete `.deb` definitivo, documentación de usuario e instalación.

**Criterios de aceptación**
- [ ] Batería E2E completa verde en Debian 13 y Ubuntu 24.04/26.04 (X11 y Wayland). *(Ubuntu 24.04: verde en X11 y en Wayland con Weston. Debian 13 y Ubuntu 26.04: preparada en CI, sin imágenes en el entorno de desarrollo.)*
- [x] Revisión de seguridad según la lista de `SECURITY.md` con informe; hallazgos altos corregidos. *(Sin altos; dos medios corregidos: `docs/fase8/REVISION_SEGURIDAD.md`.)*
- [x] `lintian` sin errores sobre el `.deb`. *(Salvo el correo provisional de Q-07.)*
- [x] Instalación, actualización desde la versión anterior y desinstalación limpias; los datos del usuario se conservan al desinstalar y al actualizar. *(En contenedor y en el sistema de pruebas; las máquinas virtuales limpias quedan para la validación final.)*
- [ ] La aplicación aparece en el menú con icono correcto en GNOME, KDE Plasma y Xfce. *(`.desktop` validado e iconos de 16 a 512 px; la comprobación visual en cada escritorio queda para el equipo.)*
- [x] Documentación de instalación, uso y solución de problemas en en y es.
- [x] Licencias de terceros generadas e incluidas.

## Fase 9 — Port knocking y operaciones masivas

**Alcance:** port knocking opcional por servidor y la sección «Operaciones masivas» (comandos, envío y descarga en varios servidores). Documentación PDF en español. Plan detallado: `docs/fase9/PHASE9_PLAN.md`; decisiones: ADR-48 y ADR-49.

**Criterios de aceptación** (estado real en `docs/fase9/INFORME_FASE9.md`)
- [x] Configuración, validación, prueba manual y uso automático del port knocking, probado contra un servidor knockd de pruebas.
- [x] Servidores sin port knocking sin cambios (regresión completa).
- [x] Comandos masivos con concurrencia, cancelación, errores por servidor y reintento.
- [x] Envío y descarga masivos por SFTP y SCP, conflictos y reintentos.
- [x] Sin comando, salida ni puertos en logs, historial de actividad ni exportaciones.
- [x] Interfaz en los 8 idiomas; documentación PDF y Markdown en `docs/`.

## 4. Después de la v1 (candidatos, sin compromiso)

Reenvío de puertos, certificados de host y de usuario gestionados en interfaz, reanudación de transferencias, sincronización de directorios, clave de recuperación opcional, AppImage/Flatpak, soporte Windows/macOS.
