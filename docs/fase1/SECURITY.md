# SECURITY — Diseño de seguridad

## 1. Objetivos

1. Ningún secreto en texto plano en disco.
2. Ninguna conexión a un servidor cuya identidad no haya sido verificada o aceptada explícitamente.
3. Ninguna vía para que el contenido remoto (nombres de archivo, salida de terminal, salida de comandos) ejecute acciones en el equipo local.
4. Ninguna puerta trasera: sin la contraseña maestra, los secretos son irrecuperables.

## 2. Modelo de amenazas

### 2.1 Activos

| Activo | Sensibilidad |
|--------|--------------|
| Contraseñas SSH y frases de paso de claves guardadas | Crítica |
| Contraseña maestra y DEK | Crítica |
| Historial de comandos (si se activa) | Alta (puede contener secretos tecleados) |
| Inventario de servidores (hosts, usuarios, puertos) | Media |
| Historial de actividad | Media |
| Claves privadas del usuario | Crítica — **no se almacenan**: solo se guarda su ruta |

### 2.2 Adversarios

| Adversario | Capacidad | ¿En alcance? |
|------------|-----------|--------------|
| A1. Acceso al disco con la app cerrada (portátil robado, copia de seguridad filtrada) | Lee la base de datos | **Sí** — principal objetivo del cifrado |
| A2. Atacante de red (MITM) | Intercepta o suplanta el servidor | **Sí** — verificación de host |
| A3. Servidor malicioso o comprometido | Envía nombres de archivo, secuencias de escape, salidas manipuladas | **Sí** |
| A4. Contenido web inyectado en la interfaz | Intenta ejecutar comandos a través del IPC | **Sí** — CSP y capacidades |
| A5. Otro usuario local sin privilegios | Intenta leer archivos | **Sí** — permisos 0600/0700 |
| A6. Malware ejecutándose como el mismo usuario con la app desbloqueada | Lee memoria, registra teclas | **No** (fuera de alcance; se reduce la ventana de exposición) |
| A7. Root local | Control total | **No** |
| A8. Cadena de suministro (dependencias comprometidas) | Código malicioso en la compilación | **Parcial** — auditoría y bloqueo de versiones |

### 2.3 Análisis STRIDE resumido

| Amenaza | Ejemplo | Mitigación |
|---------|---------|------------|
| Suplantación | MITM presenta otra clave de host | known_hosts, bloqueo ante cambio, sin aceptación automática |
| Manipulación | Modificar el texto cifrado en la BD | AEAD con datos asociados (id y tipo del secreto); cualquier cambio falla la verificación |
| Repudio | — | Historial de actividad local (no es una auditoría a prueba de manipulación; se documenta) |
| Divulgación | Secretos en logs, volcados, portapapeles | Redacción, borrado de memoria, secretos nunca enviados al frontend |
| Denegación de servicio | Servidor que envía salida infinita | Contrapresión en terminal, límites de tamaño en parsers del monitor y del SCP |
| Elevación | XSS en la WebView que llame a comandos peligrosos | CSP estricta, sin plugins shell/fs, comandos tipados, renderizado de datos remotos como texto |

## 3. Arquitectura criptográfica

### 3.1 Esquema de claves (cifrado por envoltura)

```mermaid
flowchart TB
    P[Contraseña maestra] --> A[Argon2id<br/>sal aleatoria 16 B<br/>parámetros guardados]
    A --> MK[Clave maestra derivada 32 B]
    MK --> H1[HKDF-SHA256<br/>info = 'sshm/v1/kek']
    MK --> H2[HKDF-SHA256<br/>info = 'sshm/v1/verify']
    H1 --> KEK[KEK]
    H2 --> VK[Clave de verificación]
    VK --> VER[Verificador = HMAC-SHA256 VK, constante]
    R[DEK aleatoria 32 B<br/>generada una sola vez] --> W[XChaCha20-Poly1305<br/>con KEK, nonce 24 B]
    W --> WDEK[DEK envuelta]
    R --> S[Cifrado de cada secreto<br/>XChaCha20-Poly1305, nonce aleatorio 24 B<br/>AAD = id + tipo + versión]
    R --> H3[HKDF-SHA256<br/>info = 'sshm/v1/db']
    H3 --> DBK[Clave de SQLCipher<br/>base de datos completa]
```

- **Argon2id** deriva una clave maestra de la contraseña; la contraseña nunca se usa directamente como clave ni se almacena.
- **HKDF** separa dos claves independientes a partir de la clave maestra:
  - **KEK**, que solo envuelve la DEK;
  - **clave de verificación**, que solo sirve para comprobar la contraseña.
  Así se cumple la separación entre verificación y cifrado: el verificador no revela nada útil para descifrar y la KEK nunca se usa para otra cosa.
- **DEK** aleatoria (generada con el generador del sistema operativo) cifra todos los secretos. Nunca sale del backend ni se escribe en claro.
- **XChaCha20-Poly1305** se elige frente a AES-256-GCM (ADR-07): sus nonces de 192 bits pueden generarse aleatoriamente sin riesgo práctico de colisión, no depende de instrucciones AES por hardware para ser rápido y resistente a ataques de temporización, y su implementación en Rust (RustCrypto) es pura y auditada.
- **Datos asociados (AAD):** cada secreto se liga a su identificador, tipo y versión del esquema. Copiar un texto cifrado a otra fila hace que falle el descifrado.

### 3.2 Parámetros de Argon2id

| Parámetro | Valor inicial | Justificación |
|-----------|---------------|---------------|
| Memoria | 128 MiB | Por encima de la segunda recomendación de RFC 9106 (64 MiB) |
| Iteraciones | 3–12, calibradas en el equipo para ≈ 1 s (ADR-25) | Nunca por debajo de la base de RFC 9106 |
| Paralelismo | 1 (calibrable hasta 4) | Previsible en equipos modestos |
| Sal | 16 bytes aleatorios | Única por instalación y por cambio de contraseña |
| Salida | 32 bytes | Entrada de HKDF |

Los parámetros se **guardan junto al vault** y se calibran en la Fase 2 para que el desbloqueo dure 0,5–1,5 s en el hardware de referencia. Pueden endurecerse en un cambio de contraseña sin migraciones.

### 3.3 Verificación de la contraseña

1. Derivar clave maestra con los parámetros guardados.
2. Derivar la clave de verificación y calcular el verificador.
3. Comparar en **tiempo constante** con el guardado. Si no coincide → error genérico «contraseña incorrecta».
4. Derivar la KEK y desenvolver la DEK. Si la verificación AEAD fallase con verificador correcto → error de integridad del vault (corrupción o manipulación), con mensaje distinto y evento de seguridad.

### 3.4 Cambio de contraseña maestra

1. Requiere la contraseña actual (aunque la app esté desbloqueada).
2. Nueva sal, nueva clave maestra, nueva KEK y nuevo verificador.
3. La **misma DEK** se vuelve a envolver con la nueva KEK.
4. Escritura en una sola transacción SQLite: o se guarda todo, o nada.
5. Los secretos no se tocan, por lo que el cambio es instantáneo e independiente del número de secretos.

Rotación de la DEK (re-cifrar todos los secretos y la base): **no incluida en la v1** (revisión de seguridad de la Fase 8, hallazgo S-03). Exige re-cifrar la base con SQLCipher y reescribir `vault.json` de forma atómica; está planificada para la v1.x en `docs/fase8/PLAN_ROTACION_CLAVE.md` (procedimiento, copias, recuperación ante interrupciones y pruebas). Mientras tanto, cambiar la contraseña maestra renueva la KEK y el verificador; la prueba `tests_phase8::master_password_change_keeps_every_credential` comprueba que no se pierde ninguna credencial.

### 3.5 Pérdida de la contraseña maestra

- **No existe recuperación.** No hay copia de la DEK, ni pregunta secreta, ni clave de recuperación del desarrollador.
- Como toda la base de datos está cifrada (ADR-08, Q-01), **se pierde todo lo guardado por la aplicación**: conexiones, grupos, ajustes, contraseñas, historial. Las preferencias de tema e idioma (`prefs.json`) se conservan.
- El **restablecimiento** exige escribir `RESET` y borra `vault.json`, la base de datos, sus archivos `-wal`/`-shm` y las copias previas a migraciones. Las claves SSH y los archivos de `~/.ssh` no se tocan.
- Las conexiones por **agente SSH o clave sin frase de paso** siguen funcionando sin cambios, porque esos secretos nunca estuvieron en el vault.
- Pregunta abierta (TECHNICAL_DECISIONS, Q-02): ofrecer una **clave de recuperación** generada por el usuario y guardada por él (opcional). No es una puerta trasera, pero añade complejidad; se propone dejarla para v1.x.

### 3.6 Alcance del cifrado

| Dato | Tratamiento |
|------|-------------|
| Base de datos completa (inventario, grupos, ajustes, historial) | SQLCipher con clave derivada de la DEK; HMAC por página detecta manipulaciones |
| Contraseñas SSH, frases de paso, historial de comandos | Además, cifrados campo a campo con la DEK dentro de la base de datos |
| `vault.json` | Solo metadatos criptográficos (sal, parámetros, verificador, DEK envuelta, contador de fallos); 0600 |
| `prefs.json` | Tema, idioma y estado de la barra lateral; 0600; legible sin desbloquear |

Al bloquear, la conexión a la base de datos se cierra y SQLCipher borra su copia de la clave.

## 4. Protección frente a intentos repetidos

- Retardo creciente tras fallos consecutivos de desbloqueo: 0 s, 0 s, 0 s, 2 s, 4 s, 8 s… hasta 60 s. El contador se guarda en `vault.json` para sobrevivir a reinicios.
- Limitación honesta: un atacante con la base de datos (A1) puede saltarse los retardos de la interfaz. La defensa real ante A1 es el coste de Argon2id y la fortaleza de la contraseña, por eso se exige una contraseña robusta.
- Autenticación SSH: tras 3 fallos de autenticación en la misma conexión en 5 minutos, el backend rechaza el siguiente intento con `AUTH_RETRY_CONFIRM` y la interfaz pide confirmación antes de reintentar (para no provocar bloqueos de fail2ban en el servidor). Los reintentos automáticos de transferencias no confirman nunca por su cuenta (Fase 8, hallazgo S-02).

## 5. Memoria sensible

- Tipos secretos envueltos con `secrecy`/`zeroize`: se borran al liberarse y no tienen representación legible en `Debug`.
- La DEK se mantiene en una región bloqueada en memoria (`mlock`) cuando el sistema lo permite, para evitar que llegue al swap; si no es posible, se registra un aviso.
- Los secretos descifrados para autenticarse viven solo durante la autenticación.
- **Limitación de la WebView:** la contraseña maestra y las contraseñas que el usuario teclea existen brevemente como cadenas de JavaScript, que no pueden borrarse de forma garantizada. Mitigación: el valor se envía al backend inmediatamente, el campo se vacía y no se guarda en ningún estado global. Se documenta como riesgo residual (R-06).
- Los volcados de memoria de la aplicación se desactivan (`prctl(PR_SET_DUMPABLE, 0)`), lo que también impide que otro proceso del mismo usuario se adjunte con ptrace en sistemas con Yama.
- El proceso fija `umask 077` al arrancar: todo archivo que crea (base de datos, logs, archivos auxiliares de SQLite) es privado.
- Los secretos **nunca se envían al frontend**: la interfaz solo sabe si existe un secreto guardado («contraseña guardada: sí»), nunca su valor. No hay botón «mostrar contraseña guardada».

## 6. Verificación de claves de host

### 6.1 Fuentes de confianza

| Fuente | Lectura | Escritura |
|--------|---------|-----------|
| `/etc/ssh/ssh_known_hosts` | Sí | Nunca |
| `~/.ssh/known_hosts` (y `known_hosts2`) | Sí, incluidas entradas con nombre cifrado (`HashKnownHosts`) | Solo si el usuario marca «añadir también a ~/.ssh/known_hosts» al aceptar |
| `~/.local/share/workshell/known_hosts` (propio, formato OpenSSH) | Sí | Sí, por defecto |

Escribir en el archivo propio por defecto respeta el requisito de no modificar la configuración SSH del sistema; la opción de escribir en el del usuario existe para quien quiera compartir la confianza con la terminal del sistema.

Con ProxyJump, la clave de **cada salto** se verifica por separado.

### 6.2 Comportamiento

| Situación | Comportamiento |
|-----------|----------------|
| Clave conocida y coincide | Conexión normal |
| Host desconocido | Diálogo con host, puerto, tipo de clave y huella SHA-256 (formato OpenSSH) y arte visual. Opciones: **Rechazar** (por defecto, con foco), **Aceptar solo esta vez**, **Aceptar y recordar**. Texto que explica cómo comprobar la huella en el servidor |
| Clave cambiada | **Conexión abortada.** Pantalla de advertencia con la huella antigua y la nueva, el archivo y línea donde está la antigua y explicación de posibles causas (reinstalación o ataque). No hay botón «conectar igualmente» |
| Clave cambiada, entrada en archivo propio | El usuario puede eliminar la entrada antigua desde *Ajustes → Seguridad → Hosts conocidos* y volver a conectar (verá el diálogo de host desconocido) |
| Clave cambiada, entrada en `~/.ssh/known_hosts` | La app no modifica el archivo; muestra la instrucción para que el usuario elimine la entrada él mismo con las herramientas de OpenSSH |
| Host revocado (`@revoked`) | Conexión rechazada |
| Certificados de host (`@cert-authority`) | Soporte en v1.x; en v1 se tratan como desconocidos y se informa |

No existe ningún ajuste para desactivar la verificación de host.

## 7. Autenticación SSH

- **Agente SSH** (`SSH_AUTH_SOCK`): opción preferida y recomendada en la interfaz. La app nunca ve las claves privadas.
- **Clave privada por ruta:** se lee el archivo en memoria solo para autenticarse; no se copia, no se reescribe, no se cambian permisos. Si está cifrada, se pide la frase de paso o se usa la guardada.
- **Contraseña y teclado interactivo:** contraseña guardada en el vault o pedida en el momento.
- El reenvío de agente (*agent forwarding*) **no existe en la v1**: WorkShell nunca reenvía el agente. Al importar un host con `ForwardAgent yes` se avisa de que no se aplica.
- Algoritmos: se aceptan los modernos (ed25519, ECDSA, RSA-SHA2) y se rechazan por defecto los obsoletos (ssh-rsa con SHA-1, CBC, 3DES); una opción avanzada por conexión permite habilitarlos para equipos antiguos con advertencia visible.

## 8. Contenido remoto no confiable

| Vector | Mitigación |
|--------|------------|
| Nombres de archivo con secuencias de control o HTML | Renderizado siempre como texto; caracteres de control mostrados escapados |
| SCP: servidor que envía nombres distintos a los pedidos o con `../` | El cliente SCP valida cada nombre recibido: sin separadores de ruta, sin `..`, coincide con lo solicitado en descargas de archivo único; el destino final debe quedar dentro del directorio elegido (comprobación tras normalizar). Implementado con límites de línea (4 KiB) y profundidad (64), escritura con `O_EXCL` en un temporal; pruebas con servidores maliciosos y *fuzzing* de 1 h por objetivo sin fallos (ADR-38) |
| SFTP: enlaces simbólicos que apuntan fuera del destino en descargas recursivas | No se siguen enlaces simbólicos ni al subir ni al descargar; se informan como «no transferidos» (probado contra OpenSSH, ADR-35) |
| Transferencias interrumpidas o canceladas | La cola se guarda cifrada; al reanudar se borran los temporales que quedaron (ADR-39). Escritura en temporal y renombrado; nunca queda un archivo a medias con el nombre final; nunca se sustituye sin decisión (ADR-35) |
| Monitor: salida de las sondas | Script fijo del backend (la interfaz solo elige la sesión), secciones delimitadas por un *nonce*, parsers acotados y probados con *fuzzing*; nunca se muestra un valor no leído en la muestra actual (ADR-40) |
| Historial de comandos | Desactivado por defecto; solo líneas con eco (no contraseñas), nada en pantalla alternativa; cada línea cifrada con la DEK; exportado solo si se pide expresamente (ADR-41) |
| Exportación del historial | Diálogo abierto por el backend, archivo 0600, claves de detalle con posibles secretos descartadas, celdas CSV con fórmulas neutralizadas (ADR-42) |
| Borrado remoto en grupos sensibles | La interfaz exige escribir el nombre del servidor y el backend lo comprueba de nuevo (`CONFIRMATION_REQUIRED`) |
| Terminal: secuencias de escape | xterm.js sin el complemento de portapapeles (OSC 52 no puede escribir en el portapapeles; probado en E2E), enlaces solo con confirmación y solo http/https validados en el backend, el título de ventana enviado por el servidor se ignora |
| Terminal: salida masiva | Control de flujo por créditos y búfer acotado de 2 MiB por terminal (ADR-31) |
| Terminal: pegado | Todo texto con saltos de línea pide confirmación mostrando el servidor y su grupo sensible; vale también para el botón central y el menú |
| Monitor: salidas manipuladas | Parsers estrictos con límites de tamaño; valores fuera de rango → «no disponible» |
| Banners del servidor | Mostrados como texto, truncados |

## 9. Superficie de la aplicación de escritorio

- CSP estricta, recursos empaquetados, sin acceso a red desde la WebView. `freezePrototype` desactivado por incompatibilidad con xterm.js (ADR-32).
- Portapapeles y apertura de enlaces solo mediante comandos propios protegidos por el bloqueo (ADR-33).
- Capacidades de Tauri mínimas; sin plugins `shell` ni `fs`.
- Validación de todos los parámetros de comandos en el backend (longitudes, rangos, rutas).
- Rutas locales: normalizadas; se rechazan operaciones de borrado sobre la raíz y sobre el directorio personal completo.
- Borrado local: a la papelera de freedesktop cuando está disponible; si no, borrado definitivo con confirmación explícita. Los enlaces simbólicos se borran a sí mismos, nunca su destino.
- Archivos descargados: conservan los permisos del origen (`0o777` como máximo; nunca setuid, setgid ni sticky).
- Notificaciones del escritorio (Fase 7): solo para transferencias y desconexiones, desactivables, y solo con la ventana sin foco. El permiso se pide al activarlas. El texto no incluye rutas ni nombres de archivo, solo el nombre de la conexión.
- La app no se ejecuta como root: si detecta UID 0, muestra un aviso y se niega a continuar (salvo variable de entorno de desarrollo documentada).

## 10. Logs, historial y exportaciones

- Nunca registran: contraseñas, frases de paso, claves, la DEK, contenido de terminal, contenido de archivos.
- Sí registran: host, usuario, puerto, acción, resultado, código de error, rutas de archivos transferidos.
- Exportación del historial: no incluye el historial de comandos salvo petición explícita y aviso.
- Copia de seguridad (Fase 7, ADR-44): la base se copia con `sqlcipher_export` a una base adjunta con la misma clave, sin pasar nunca por texto plano. Junto a ella van `vault.json` y el `known_hosts` propio. La carpeta es 0700 y los archivos 0600. Sin la contraseña maestra la copia no se puede abrir (comprobado: ni cabecera SQLite ni secretos en claro).
- Exportar conexiones: JSON 0600 sin contraseñas, frases de paso ni claves.
- Prueba automática de no regresión: en las pruebas de integración se usan secretos con un marcador único y se comprueba que no aparecen en logs, base de datos (en claro) ni exportaciones.

### 10.1 Port knocking y operaciones masivas (Fase 9)

- La secuencia de port knocking no se registra en logs, historial de actividad, eventos de progreso ni exportaciones. Solo se envía a la dirección del servidor configurado, desde este equipo, y nunca se modifica el cortafuegos remoto. Si falla, no se intenta SSH (ADR-48).
- Operaciones masivas: nada se ejecuta al seleccionar; confirmación con el comando exacto y número de servidores tecleado en los casos de riesgo, comprobado también en el backend. Cada servidor verifica su clave de host y se autentica como siempre; nunca se añade `sudo`. El historial de actividad no guarda el comando ni la salida; el historial de comandos (cifrado, opcional) no guarda comandos que parecen llevar secretos (ADR-49).
- Prueba automática: `tests_phase9::bulk_command_errors_are_per_server_and_secrets_stay_out_of_history` busca un secreto marcado en todos los archivos de datos y logs; `e2e/phase9.mjs` repite la comprobación con la aplicación real.

## 11. Cadena de suministro

- `Cargo.lock` y `package-lock.json` versionados.
- `cargo audit` y `cargo deny` (licencias, avisos, orígenes) en cada integración continua; `npm audit` para el frontend.
- **russh** ha publicado numerosos avisos de seguridad en 2026, corregidos en versiones recientes: se fija una versión mínima corregida y se vigilan sus avisos (R-01).
- Revisión manual de cada dependencia nueva según los criterios de `DEPENDENCIES.md`.

## 12. Paquete y sistema

- El `.deb` no tiene scripts de mantenedor que modifiquen configuración SSH, usuarios, grupos ni servicios.
- No se instalan servicios ni demonios.
- Desinstalar no toca los datos del usuario (política de Debian); el procedimiento de borrado manual está en `PACKAGING.md`.

## 13. Riesgos residuales aceptados

| Riesgo | Motivo de aceptación |
|--------|---------------------|
| Malware con los privilegios del usuario y la app desbloqueada | Fuera del alcance de cualquier aplicación de usuario; se limita la ventana con bloqueo automático |
| Cadenas JS no borrables en la WebView | Limitación de la plataforma; exposición breve |
| Metadatos (inventario de servidores) en claro | Ver ADR-08 / Q-01 |
| Historial de actividad modificable por el propio usuario | No pretende ser un registro forense |
| `SSHM_E2E_EXPORT_DIR` (pruebas) también funciona en el binario publicado: copia y exportaciones van a esa carpeta sin diálogo | Solo quien ya controla el entorno del usuario puede fijarla (A6, fuera de alcance); los archivos siguen siendo 0600 y la copia, cifrada |
| `SSHM_ALLOW_ROOT_FOR_DEVELOPMENT` permite arrancar como root | Root está fuera de alcance (A7); variable documentada solo para desarrollo |
| En una sesión Wayland sin XWayland ni protocolo *data-control*, el portapapeles no funciona | Limitación del sistema; GNOME y KDE traen XWayland. La aplicación lo indica con «No se ha podido copiar» |
