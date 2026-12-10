# DEPENDENCIES — Lista de dependencias

Versiones observadas en diciembre de 2026; se fijarán y verificarán al iniciar la Fase 2. Ninguna dependencia está instalada todavía.

## Criterios de admisión

Una dependencia entra solo si: (1) resuelve algo que no conviene escribir a mano o que sería inseguro escribir a mano, (2) está mantenida, (3) tiene licencia compatible (verificada con `cargo deny`), (4) no arrastra un árbol desproporcionado. Cada incorporación nueva se registra aquí con su motivo.

## 1. Backend (Rust)

| Crate | Propósito | Motivo / alternativa descartada |
|-------|-----------|--------------------------------|
| `tauri` 2.x (2.12 actual) | Marco de escritorio | Requisito |
| `tauri-build` | Compilación | Requisito de Tauri |
| `tauri-plugin-dialog` | Selector de archivo de clave y de directorio | Diálogo nativo; evita exponer el sistema de archivos |
| `tauri-plugin-clipboard-manager` | Copiar/pegar en terminal | `navigator.clipboard` es poco fiable en WebKitGTK/Wayland. Solo se usa desde el backend (ADR-33) |
| `tauri-plugin-notification` | Avisos de escritorio | RF-CFG-07 |
| `tauri-plugin-opener` | Abrir enlaces http/https tras confirmación | Solo se invoca desde el backend |
| `tokio` | Runtime asíncrono | Lo usa Tauri y russh |
| `russh` 0.66.1 (`ring`, sin CBC) | Cliente SSH, agente, canales | ADR-02; versión mínima por avisos de seguridad 2026 |
| `russh-sftp` 4.x | Cliente SFTP | ADR-03 |
| `hmac` + `sha1` | Nombres cifrados de known_hosts (formato fijado por OpenSSH: HMAC-SHA1) | Solo para comparar, nunca para proteger datos |
| `ring` | Backend criptográfico de russh | ADR-21 (resuelta) |
| `rusqlite` con `bundled-sqlcipher-vendored-openssl` | Base de datos cifrada (SQLCipher) | ADR-06, ADR-08 |
| `rusqlite_migration` | Migraciones | Evita escribir el control de versiones del esquema; alternativa: tabla propia simple |
| `argon2` | Derivación de clave | RustCrypto, auditado |
| `chacha20poly1305` | Cifrado autenticado (XChaCha20-Poly1305) | RustCrypto |
| `hkdf`, `sha2`, `hmac` | Subclaves y verificador | RustCrypto |
| `rand_core` / `getrandom` | Aleatoriedad del sistema | Estándar |
| `zeroize`, `secrecy` | Borrado de secretos en memoria | Estándar |
| `subtle` | Comparación en tiempo constante | Estándar |
| `serde`, `serde_json` | Serialización IPC y JSON en BD | Estándar |
| `thiserror` | Tipos de error | Estándar |
| `tracing`, `tracing-subscriber`, `tracing-appender` | Logs con rotación | ADR-15 |
| `uuid` (v7) | Identificadores | — |
| `directories` | Rutas XDG | Evita reimplementar la especificación XDG |
| `trash` | Enviar a la papelera los borrados locales | Alternativa: implementar la especificación freedesktop de papelera (no compensa) |
| `ts-rs` | Generar tipos TypeScript | ADR-14 |
| — (parser propio) | Importación de `~/.ssh/config` | ADR-30 |
| `libc` | `mlock`, `prctl` | Llamadas puntuales de seguridad |

**Desarrollo y pruebas (no se distribuyen):** `proptest`, `cargo-fuzz`/`libfuzzer-sys`, `tempfile`, `insta` (instantáneas de parsers), `cargo-audit`, `cargo-deny`, `cargo-llvm-cov`.

**Descartadas explícitamente:** `ssh2` (libssh2, ver ADR-02), `openssh` (procesos del sistema), `portable-pty` (no hace falta PTY local), `sqlx` (ADR-06), `tauri-plugin-stronghold` (ADR-07), `tauri-plugin-shell`, `tauri-plugin-fs`, `tauri-plugin-sql` (ADR-13), `chrono` (basta con enteros UTC y `time` si hiciera falta).

## 2. Frontend (npm)

| Paquete | Propósito | Motivo |
|---------|-----------|--------|
| `react`, `react-dom` | Interfaz | Requisito |
| `typescript` | Lenguaje | Requisito |
| `vite`, `@vitejs/plugin-react` | Empaquetado y desarrollo | Estándar en Tauri |
| `@tauri-apps/api` y los paquetes JS de los plugins usados | Puente IPC | Requisito |
| `tailwindcss` 4.x (4.3 actual), `@tailwindcss/vite` | Estilos | Requisito |
| `lucide-react` | Iconos | Requisito |
| `@xterm/xterm` 6.x | Terminal | ADR-05 |
| `@xterm/addon-fit`, `@xterm/addon-search`, `@xterm/addon-web-links`, `@xterm/addon-unicode11` | Ajuste, búsqueda, enlaces, anchos Unicode | ADR-05 |
| `i18next`, `react-i18next` | Traducciones | UI_UX §7 |
| `zustand` | Estado | ADR-12 |
| `react-router` | Navegación | ADR-12 |
| Primitivas Radix UI (dialog, tabs, alert-dialog, tooltip) | Accesibilidad de componentes complejos | Construir diálogos accesibles a mano es costoso y propenso a errores |
| `@tauri-apps/plugin-dialog` | Selector nativo del archivo de clave privada | ADR-13; permiso `dialog:allow-open` únicamente |
| `@tanstack/react-virtual` | Listas largas (historial, directorios grandes) | Rendimiento con miles de filas |
| Fuentes Inter y JetBrains Mono (archivos locales) | Tipografía | Sin CDN; licencia OFL |

**Desarrollo y pruebas:** `vitest`, `@testing-library/react`, `@testing-library/user-event`, `jsdom`, `axe-core`, `eslint` (+ reglas para React, hooks e i18n), `prettier`, `@wdio/*` + `tauri-driver` para E2E.

**Descartadas:** librerías de componentes completas (MUI, Ant Design: pesadas y con estética propia), librerías de gráficos completas para el monitor (bastan mini gráficos SVG propios; se reevaluará si el monitor crece).

## 3. Sistema

| Paquete | Dónde | Motivo |
|---------|-------|--------|
| `libwebkit2gtk-4.1-0`, `libgtk-3-0` | Ejecución | WebView de Tauri en Linux |
| `libwebkit2gtk-4.1-dev`, `build-essential`, `pkg-config`, `librsvg2-dev`, `libssl-dev`¹ | Compilación (contenedor Debian 12) | Requisitos de Tauri |
| `webkitgtk-webdriver`, `xvfb` | Pruebas E2E | tauri-driver en Linux |
| Docker o Podman | Pruebas de integración | Servidores OpenSSH de prueba |
| `openssh-client` | Sugerido | `ssh-agent`, `ssh-keygen` para el usuario |

¹ Se confirmará si es necesario según el backend criptográfico elegido.
