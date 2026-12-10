# WorkShell — Documentación de la Fase 1

> Estado: **Fases 1 a 4 aprobadas el 9-12-2026 (Q-09: sí); Fases 5a y 5b aprobadas el 9-12-2026 (0.6.0); Fase 6 aprobada el 10-12-2026 (0.7.0); Fase 7 aprobada el 10-12-2026 (0.8.0; RNF-12 reformulado a < 280 MiB); Fase 8 revisada; candidata 0.9.1 con licencia, idiomas completos y documentación para la 1.0.0**. Fase 1 aprobada el 9-12-2026 (Q-01: SQLCipher; Q-03: mantener sesiones; Q-05: cian). Documentos actualizados con esas respuestas y con las decisiones de la Fase 2 (ADR-25 a ADR-28).
> Fecha: 9 de diciembre de 2026 · Versión del documento: 0.1
> Esta fase no contiene código, prototipos ni dependencias instaladas.

## Qué es WorkShell

Aplicación de escritorio para Linux (Debian 13 y Ubuntu) que reúne en una sola interfaz la gestión de conexiones SSH, una terminal integrada real, la transferencia de archivos por SFTP y SCP, la monitorización básica de servidores sin agentes y un historial de actividad. Todos los secretos quedan protegidos por una contraseña maestra.

Stack previsto: **Tauri 2 · Rust · React · TypeScript · SQLite · Tailwind CSS · Lucide**, con **russh** como motor SSH único y **xterm.js** como emulador de terminal.

## Índice de documentos

| # | Documento | Contenido |
|---|-----------|-----------|
| 1 | [PROJECT_OVERVIEW.md](PROJECT_OVERVIEW.md) | Visión, usuarios, alcance, principios y glosario |
| 2 | [REQUIREMENTS.md](REQUIREMENTS.md) | Requisitos funcionales y no funcionales con identificadores y prioridad |
| 3 | [ARCHITECTURE.md](ARCHITECTURE.md) | Arquitectura técnica, módulos, flujos, IPC, concurrencia y errores |
| 4 | [SECURITY.md](SECURITY.md) | Modelo de amenazas, cifrado, contraseña maestra, verificación de hosts |
| 5 | [DATABASE_DESIGN.md](DATABASE_DESIGN.md) | Modelo de datos SQLite, migraciones y retención |
| 6 | [UI_UX_DESIGN.md](UI_UX_DESIGN.md) | Identidad visual, pantallas, navegación, accesibilidad e i18n |
| 7 | [DEVELOPMENT_ROADMAP.md](DEVELOPMENT_ROADMAP.md) | Fases, entregables y criterios de aceptación |
| 8 | [TESTING_STRATEGY.md](TESTING_STRATEGY.md) | Estrategia de pruebas sin servidores externos |
| 9 | [PACKAGING.md](PACKAGING.md) | Paquete `.deb`, integración en el escritorio, instalación y desinstalación |
| 10 | [TECHNICAL_DECISIONS.md](TECHNICAL_DECISIONS.md) | Registro de decisiones (ADR) con alternativas y preguntas abiertas |
| 11 | [DEPENDENCIES.md](DEPENDENCIES.md) | Lista justificada de dependencias |
| 12 | [RISKS.md](RISKS.md) | Registro de riesgos y mitigaciones |

Los documentos 11 y 12 no estaban en la lista mínima; se separan porque la petición incluye expresamente una lista de dependencias y otra de riesgos, y así se pueden revisar de forma independiente.

## Cómo leer esta documentación

1. Empieza por **PROJECT_OVERVIEW** y **TECHNICAL_DECISIONS** (sección «Preguntas abiertas»): ahí están las decisiones que necesitan tu aprobación.
2. **SECURITY** y **ARCHITECTURE** concentran el diseño técnico de fondo.
3. **DEVELOPMENT_ROADMAP** contiene los criterios de aceptación de cada fase; ninguna fase empieza sin que estén aprobados.

## Convenciones

- Identificadores de requisitos: `RF-<módulo>-<n>` (funcionales) y `RNF-<n>` (no funcionales).
- Identificadores de decisiones: `ADR-<n>`. Riesgos: `R-<n>`.
- Prioridad MoSCoW: **M** (imprescindible en v1), **S** (debería), **C** (podría), **W** (no en v1).
- Los nombres de módulos de la interfaz se mantienen en inglés (Dashboard, Connections…) porque son las etiquetas del idioma base de la aplicación; el resto de la documentación está en español.
- Las versiones de dependencias citadas son las observadas en diciembre de 2026 y se volverán a verificar al iniciar la Fase 2.

## Datos pendientes de confirmar (no se han inventado)

- Licencia del proyecto.
- Nombre y correo del mantenedor para el paquete Debian.
- Identificador de aplicación (reverse-DNS) y URL del repositorio.
