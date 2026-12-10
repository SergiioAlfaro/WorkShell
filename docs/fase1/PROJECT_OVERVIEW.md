# PROJECT_OVERVIEW — Visión general del proyecto

## 1. Visión

WorkShell es una aplicación de escritorio para Linux que sustituye la práctica de abrir varias terminales, recordar direcciones y mover archivos con comandos sueltos por un único espacio de trabajo gráfico, seguro y predecible.

La aplicación debe trabajar con **servidores reales y conexiones reales**: una terminal que se comporta como cualquier emulador de terminal, transferencias que funcionan con servidores OpenSSH estándar y una seguridad que no se relaja para ganar comodidad.

## 2. Objetivos

| Objetivo | Cómo se mide |
|----------|--------------|
| Centralizar la administración SSH | Conectar, abrir terminal, transferir y monitorizar desde una sola ventana |
| Proteger los secretos | Ningún secreto en texto plano en disco; todo detrás de la contraseña maestra |
| Ser utilizable por principiantes | Un usuario nuevo crea su primera conexión y abre una terminal en menos de 3 minutos sin documentación |
| Ser útil para administradores | Importación de `~/.ssh/config`, agente SSH, atajos de teclado, varias sesiones simultáneas |
| Ser ligera | Objetivos de memoria y arranque definidos en `REQUIREMENTS.md` (RNF de rendimiento) |
| Ser mantenible | Arquitectura modular en crates Rust y features React independientes, con pruebas automatizadas |

## 3. Usuarios objetivo

| Perfil | Necesidades | Implicaciones de diseño |
|--------|-------------|------------------------|
| **Principiante** (estudiante, laboratorio Debian, máquinas virtuales) | Guía, mensajes claros, no romper nada | Asistentes, textos explicativos, confirmaciones, valores por defecto seguros |
| **Administrador ocasional** (servidores personales, VPS) | Rapidez, favoritos, transferir archivos sin recordar sintaxis | Dashboard, accesos rápidos, explorador de dos paneles |
| **Administrador avanzado** (desarrollo, producción) | Agente SSH, claves, varias sesiones, no equivocarse de servidor | Importación de config, indicadores de servidor siempre visibles, grupos sensibles con confirmación reforzada |

## 4. Alcance de la versión 1

### Incluido

- Dashboard, Connections Manager, File Transfer (SFTP y SCP), Terminal SSH, Remote Monitor, History & Activity, Groups Manager, Settings, Help/About.
- Contraseña maestra con cifrado autenticado de secretos.
- Verificación de claves de host respetando `known_hosts`.
- Interfaz en 8 idiomas (inglés y español completos en la primera entrega; resto en la fase de pulido).
- Temas claro y oscuro con color principal morado.
- Paquete `.deb` para Debian 13 y Ubuntu (24.04 LTS y 26.04 LTS como objetivos probados).

### Excluido de la v1 (con motivo)

| Excluido | Motivo |
|----------|--------|
| Windows y macOS | Requisito explícito; la arquitectura no lo impide |
| Administración masiva (ejecutar en N servidores) | Requisito explícito; alto riesgo de operar sobre el servidor equivocado |
| Reenvío de puertos (túneles) gestionado por la interfaz | No solicitado; candidato para v1.x |
| Sincronización en la nube de conexiones | No solicitado; amplía la superficie de ataque |
| Agentes instalados en los servidores | Prohibido por requisito |
| Reanudación de transferencias parciales | Coste elevado; v1 marca las transferencias interrumpidas y permite reintentarlas desde cero |
| Autenticación GSSAPI/Kerberos | No soportada por el motor SSH elegido; uso minoritario en el público objetivo |

## 5. Principios de diseño

1. **Seguridad por defecto.** Ningún atajo que desactive la verificación de host, ningún secreto en logs.
2. **Nada silencioso.** Ninguna transferencia, error o cambio de clave de host pasa sin informar.
3. **Contexto siempre visible.** El usuario sabe en todo momento sobre qué servidor actúa.
4. **Verdad en los datos.** Si una métrica no se puede obtener, se muestra «no disponible», nunca un valor inventado.
5. **El backend decide.** La interfaz solicita operaciones tipadas; nunca ejecuta comandos arbitrarios.
6. **Respeto por el sistema.** No modificar la configuración SSH global ni copiar o modificar claves privadas.
7. **Calidad antes que cantidad.** Una funcionalidad incompleta no se publica.

## 6. Resumen de la solución técnica

```mermaid
flowchart LR
    U[Usuario] --> UI[Interfaz React + TypeScript<br/>xterm.js · Tailwind · Lucide · i18next]
    UI -- comandos tipados / canales IPC --> BE[Backend Rust · Tauri 2]
    BE --> V[Vault<br/>Argon2id + XChaCha20-Poly1305]
    BE --> DB[(SQLite)]
    BE --> SSH[Motor SSH russh]
    SSH --> T[Terminal PTY remota]
    SSH --> F[SFTP · SCP]
    SSH --> M[Monitor vía exec]
    SSH --> A[ssh-agent del sistema]
    SSH --> KH[known_hosts]
    SSH <--> S[(Servidores remotos)]
```

Las razones de cada elección están en `TECHNICAL_DECISIONS.md`.

## 7. Glosario

| Término | Significado |
|---------|-------------|
| **Conexión** | Configuración guardada de un servidor (host, puerto, usuario, autenticación) |
| **Sesión** | Conexión SSH autenticada y activa; puede llevar varios canales |
| **Canal** | Flujo multiplexado dentro de una sesión: terminal, SFTP, SCP o exec de monitorización |
| **Vault** | Subsistema que custodia la clave de datos y cifra/descifra secretos |
| **DEK** | Data Encryption Key: clave aleatoria que cifra los secretos |
| **KEK** | Key Encryption Key: clave derivada de la contraseña maestra que protege la DEK |
| **Huella** | Hash SHA-256 de la clave pública del servidor, en el formato de OpenSSH |
| **TOFU** | Trust On First Use: confiar en la clave de un host la primera vez, tras confirmación explícita |
| **Grupo sensible** | Grupo marcado para pedir confirmaciones reforzadas (p. ej. Producción) |
