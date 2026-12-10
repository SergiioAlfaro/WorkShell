# Prueba técnica de russh (inicio de la Fase 3)

Fecha: 9 de diciembre de 2026 · Decisión evaluada: ADR-02 (russh como motor SSH único) · **Resultado: superada.**

## Entorno

- russh **0.66.1** (incluye las correcciones de los avisos de seguridad publicados en 2026) y russh-sftp **4.0.0**.
- Backend criptográfico **`ring`** (ADR-21), sin CBC; algoritmos SHA-1 solo con la opción por conexión «algoritmos antiguos».
- Servidores OpenSSH reales en contenedores (`test/ssh-servers`), construidos aquí sobre Ubuntu 24.04 porque este entorno no tiene acceso a imágenes Debian. Variantes: normal, sin SFTP, sin `scp`, bastión + servidor interno solo accesible desde el bastión.
- Las pruebas son permanentes: `crates/sshm-ssh/tests/openssh.rs` (se ejecutan con `SSHM_TEST_SSH=1`).

## Criterios y resultados

| # | Punto crítico | Resultado | Evidencia |
|---|---------------|-----------|-----------|
| 1 | Compila con `ring` y negocia con OpenSSH | ✅ | Todas las pruebas |
| 2 | Contraseña (guardada, preguntada, guardada obsoleta → se pregunta una vez) | ✅ | `password_and_host_key_learning`, `wrong_password_then_asked` |
| 3 | Fallo y cancelación de autenticación diferenciados | ✅ | `auth_failure_and_cancel` |
| 4 | Clave ed25519 sin modificar el archivo | ✅ | `ed25519_key` (compara bytes antes/después) |
| 5 | Clave RSA con frase de paso: guardada, preguntada, 3 intentos | ✅ | `rsa_key_with_passphrase` |
| 6 | Teclado interactivo (PAM) | ✅ | `keyboard_interactive` |
| 7 | Agente SSH; sin agente pasa al siguiente método e informa | ✅ | `ssh_agent` |
| 8 | Host desconocido rechazado → nada guardado | ✅ | `rejected_and_changed_host_keys` |
| 9 | Clave cambiada → conexión abortada, nunca se ofrece aceptarla | ✅ | Ídem |
| 10 | known_hosts con nombres cifrados generados por OpenSSH (`ssh-keyscan -H`) | ✅ | `hashed_known_hosts_from_openssh` |
| 11 | ProxyJump verificando la clave de **ambos** saltos | ✅ | `proxy_jump_verifies_both_hops` |
| 12 | Detección de SFTP y SCP disponibles | ✅ | `sftp_and_scp_availability` |
| 13 | 10 sesiones simultáneas a 3 servidores; cerrar una no afecta al resto | ✅ | `ten_simultaneous_sessions` |
| 14 | Errores de red diferenciados (rechazo, DNS) | ✅ | `refused_and_dns_errors` |
| 15 | Servidor congelado detectado en < 30 s | ✅ **24,2 s** | `keepalive_detects_dead_server` (pausa el contenedor) |
| 16 | Rendimiento SFTP ≥ 70 % del de OpenSSH | ✅ **142 %** | `sftp_throughput_vs_openssh`: 375 MiB/s frente a 264 MiB/s (256 MiB, local) |

## Observaciones

- La verificación del host es un *callback* asíncrono de russh: el diálogo de la interfaz se espera dentro del propio apretón de manos, sin procesos auxiliares ni análisis de texto, como se preveía en ADR-02.
- El tiempo máximo de conexión se **pausa** mientras el usuario decide sobre una huella, para que una decisión lenta no se convierta en un falso «tiempo agotado».
- `~/.ssh/config`: no se usa `russh-config` ni `ssh2-config`. Se escribió un parser propio limitado al subconjunto que se importa (ADR-11), con 8 pruebas y *fuzzing*; resuelve `Include` con comodines, la regla «el primer valor gana», `Host` con negación y avisa de lo no soportado.
- El throughput SFTP medido en local no refleja la red real; la comparación relativa es lo que importa. Se repetirá en red local en la Fase 5.

## Riesgos que siguen abiertos

- **R-01**: russh sigue siendo la dependencia más sensible. Mitigación activa: versión ≥ 0.66.1, `cargo audit` en CI, motor detrás de `sshm-ssh`.
- **Sin soporte en v1**: GSSAPI/Kerberos, `ProxyCommand`, varios saltos encadenados en una sola línea `ProxyJump a,b` (sí se admite encadenar conexiones guardadas: A salta por B, que salta por C) y certificados de host.

## Conclusión

russh supera todos los puntos críticos. Se mantiene ADR-02 y se continúa con la Fase 3 sin alternativa.
