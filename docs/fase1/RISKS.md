# RISKS — Registro de riesgos

Probabilidad (P) e impacto (I): Alta / Media / Baja.

| ID | Riesgo | P | I | Mitigación | Fase |
|----|--------|---|---|-----------|------|
| R-01 | **russh**: vulnerabilidades (en 2026 se han publicado numerosos avisos, ya corregidos) o carencias funcionales (ProxyJump, algoritmos, rendimiento SFTP) | Media | Alta | Versión mínima corregida; `cargo audit` en CI; spike con criterios de salida; motor tras una interfaz interna; pruebas contra OpenSSH real | 3 |
| R-02 | Protocolo SCP: servidores sin `scp`, protocolo desactivado (`/etc/ssh/disable_scp` en algunas distribuciones), comportamientos distintos entre implementaciones, ataques por nombres manipulados | Alta | Media | SFTP por defecto; errores claros; validación estricta; fuzzing; servidor de prueba malicioso | 5b |
| R-03 | Bloqueos de la interfaz por salida masiva de terminal o IPC | Media | Alta | Canales con lotes binarios y contrapresión; medición en criterios de aceptación | 4 |
| R-04 | Incompatibilidad de glibc o de dependencias entre Debian 13 y Ubuntu | Alta si se compila en Debian 13 | Alta | Compilar en Debian 12; instalar y probar en cada CI | 2 |
| R-05 | WebKitGTK: pantalla en blanco o fallos de renderizado con ciertos controladores gráficos (NVIDIA, máquinas virtuales) | Media | Media | Renderizador sin WebGL por defecto; guía de solución de problemas con las variables de entorno de WebKitGTK conocidas; pruebas en VM | 7–8 |
| R-06 | Secretos tecleados que permanecen brevemente en memoria de la WebView | Alta (inevitable) | Baja | Envío inmediato al backend, sin estado global, documentado como riesgo residual | 2 |
| R-07 | Usuario pierde la contraseña maestra | Media | Media | Advertencias claras; restablecimiento que conserva conexiones; recomendación de usar agente SSH | 2 |
| R-08 | Operación accidental sobre el servidor equivocado | Media | Alta | session_id obligatorio; nombre y color del servidor en todos los diálogos; grupos sensibles; prueba E2E anti-confusión | 3–5 |
| R-09 | Importación de `~/.ssh/config` incompleta o malinterpretada | Media | Media | Vista previa; informe de lo no soportado; pruebas con configuraciones reales anonimizadas | 3 |
| R-10 | Calidad de traducciones en ca, gl, eu, fr, it, pt | Alta | Media | Traducir al final (F7); revisión por hablantes nativos; diseño con margen de longitud | 7 |
| R-11 | Monitor con datos engañosos (formatos distintos, contenedores, sistemas no Linux) | Media | Media | Parsers estrictos, estado «no disponible», pruebas con varias distribuciones y BusyBox | 6 |
| R-12 | Alcance excesivo para una persona (8 fases, 7 módulos) | Media | Alta | Revisión al final de cada fase; prioridades MoSCoW; Fase 5 dividida; funcionalidades C retirables | Todas |
| R-13 | Exceder `MaxSessions` del servidor al multiplexar muchos canales | Baja | Media | Límite de canales por sesión y apertura de sesión adicional | 3–4 |
| R-14 | Protecciones del servidor (fail2ban) bloquean al usuario por reintentos | Media | Media | Reutilización de sesión; confirmación tras 3 fallos de autenticación; sin reintentos automáticos de autenticación | 3 |
| R-15 | Conflictos de atajos entre la app y programas de terminal | Media | Baja | La terminal tiene prioridad sobre atajos de la app; lista validada en Fase 4 | 4 |
| R-16 | Dependencia comprometida (cadena de suministro) | Baja | Alta | Lockfiles, `cargo deny`, `npm audit`, pocas dependencias, revisión de cada alta | Todas |
| R-17 | Pruebas de integración imposibles sin Docker en algún entorno | Media | Baja | Servidor russh en proceso como nivel mínimo siempre disponible | 2 |
| R-18 | ~~Inventario de servidores legible por quien acceda al disco~~ **Cerrado**: base de datos completa cifrada (Q-01) | — | — | SQLCipher (ADR-08) | 2 |
| R-21 | Al cifrar toda la base de datos, perder la contraseña maestra borra también el inventario de servidores | Media | Media | Advertencia en el asistente; copia de seguridad cifrada (Fase 7); recomendación de usar agente SSH | 2 |
| R-19 | Nombre de paquete `workshell` en conflicto con un paquete existente | Baja | Baja | Comprobación en Fase 2; nombre alternativo preparado | 2 |
| R-20 | Cambios incompatibles en Tauri 2.x, xterm.js 6.x o Tailwind 4.x durante el desarrollo | Media | Baja | Versiones fijadas; actualizaciones planificadas entre fases, no durante | Todas |
| R-22 | OpenSSL 3.6 va incluido en el binario (lo usa SQLCipher): sus parches de seguridad no llegan con las actualizaciones del sistema | Media | Media | `cargo audit` vigila `openssl-src`; publicar versión nueva de WorkShell ante cada aviso de OpenSSL | Todas |
