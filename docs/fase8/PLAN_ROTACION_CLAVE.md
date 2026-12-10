# S-03 · Plan de rotación de la clave de cifrado (DEK) para la versión 1.x

Estado: **planificado, no implementado.** La versión 1.0.0 no incluye la rotación de la clave de cifrado de datos (DEK). Este documento fija cómo se hará en la 1.x para que el cambio no pueda dejar datos a medias ni corromper la base.

## 1. Cómo funciona hoy el cifrado

```
contraseña maestra ──Argon2id(sal, 128 MiB, ~1 s)──► secreto de 32 B
        secreto ──HKDF "sshm/v1/kek"────► KEK  (envuelve la DEK)
        secreto ──HKDF "sshm/v1/verify"─► verificador (comprueba la contraseña)

DEK (32 B aleatorios, generada una vez al crear el vault)
        DEK ──HKDF "sshm/v1/db"──► clave de SQLCipher (toda la base: workshell.db)
        DEK ──XChaCha20-Poly1305, AAD "sshm/v1/secret|<id>|<tipo>"──► cada secreto guardado
```

- `vault.json` guarda la sal, los parámetros de Argon2id, el verificador y la DEK envuelta con la KEK (XChaCha20-Poly1305, AAD `sshm/v1/dek-wrap`). Nunca guarda la contraseña ni la DEK en claro.
- `workshell.db` está cifrada entera con SQLCipher usando la clave derivada de la DEK.
- Además, hay datos cifrados campo a campo con la DEK, con su identificador y tipo como datos asociados:
  - tabla `secrets`: contraseñas y frases de paso guardadas;
  - tabla `command_history`: historial de órdenes opcional.
- En memoria, la DEK vive en una página bloqueada con `mlock` y se borra (`zeroize`) al bloquear.

## 2. Contraseña maestra frente a clave de cifrado

| | Contraseña maestra | DEK (clave de cifrado de datos) |
|---|---|---|
| Quién la conoce | El usuario | Nadie: se genera al azar y solo existe envuelta en `vault.json` y, desbloqueada, en memoria |
| Qué protege | Solo la DEK: deriva la KEK que la envuelve | Toda la base (SQLCipher) y cada secreto |
| Al cambiarla | Se reescribe `vault.json` con sal y KEK nuevas; **la DEK y la base no cambian** | Hay que re-cifrar la base entera y cada secreto |
| Coste | Un segundo (Argon2id) y una escritura atómica de un archivo pequeño | Proporcional al tamaño de la base; segundos o minutos |
| Riesgo si se interrumpe | Ninguno: el `vault.json` antiguo sigue intacto hasta el `rename` atómico | Alto sin un procedimiento transaccional (este plan) |

**Comprobado en esta fase:** cambiar la contraseña maestra conserva todas las credenciales. La prueba `tests_phase8::master_password_change_keeps_every_credential` hace lo siguiente:

1. Guarda una contraseña y una frase de paso y graba historial de órdenes cifrado.
2. Cambia la contraseña. Un intento con la contraseña actual equivocada no modifica nada.
3. Bloquea y comprueba que la contraseña antigua ya no abre y la nueva sí.
4. Comprueba que los secretos y el historial siguen descifrándose, también tras «reiniciar» con un estado nuevo sobre los mismos archivos.
5. Contra el servidor OpenSSH de pruebas, comprueba que la contraseña guardada sigue sirviendo para entrar sin que se pida.

## 3. Cuándo rotar la DEK

La rotación protege si la DEK ha podido quedar expuesta: un volcado de memoria, un equipo comprometido mientras la aplicación estaba desbloqueada o una copia de seguridad antigua en manos de un tercero junto con la contraseña. No sustituye al cambio de contraseña, que es lo que conviene si solo se sospecha de la contraseña.

## 4. Procedimiento de rotación

Será una acción avanzada en **Ajustes → Seguridad → Renovar la clave de cifrado**. Exige la contraseña maestra, aunque la aplicación ya esté desbloqueada. Se ejecuta con todas las sesiones y transferencias detenidas, porque se cierran las conexiones a la base.

1. **Comprobaciones previas.**
   - Verificar la contraseña: la DEK actual (`DEK₁`) se obtiene de nuevo desde `vault.json`.
   - `PRAGMA integrity_check` y `PRAGMA cipher_integrity_check` sobre la base actual.
   - Espacio libre de al menos 2,5 veces el tamaño de la base.
   - No hay ninguna rotación a medias (§6).
2. **Copia de seguridad obligatoria** (§5) de `workshell.db`, `vault.json` y `known_hosts`, en `rotation-<marca>/` dentro de la carpeta de datos (0700). Se comprueba que la copia se abre con `DEK₁` antes de seguir.
3. **Generar `DEK₂`** (32 B de `getrandom`) en una página `mlock`.
4. **Base nueva en archivo aparte:**
   - `ATTACH 'workshell.db.rotating' AS nueva KEY <clave de DEK₂>`;
   - `SELECT sqlcipher_export('nueva')`;
   - copiar `user_version`.

   La base original no se toca.
5. **Re-cifrar los campos en la base nueva, en una sola transacción.** Para cada fila de `secrets` y `command_history`: descifrar con `DEK₁` (verificando el AAD), cifrar con `DEK₂` y un nonce nuevo, y actualizar la fila. Si una fila no se descifra, se aborta todo: nunca se pierde un secreto «en silencio». Después, `COMMIT`.
6. **Verificar la base nueva:**
   - abrirla de cero con `DEK₂`;
   - `integrity_check`;
   - mismo número de filas en cada tabla;
   - todos los secretos se descifran con `DEK₂`;
   - `user_version` igual al original.
7. **Preparar `vault.json` nuevo:** `DEK₂` envuelta con la KEK actual (misma contraseña, sal nueva) y el campo `rotation: { from: <huella DEK₁>, to: <huella DEK₂>, started_at }`. Se escribe como `vault.json.rotating`. Las huellas son HMAC de un texto fijo y no revelan la clave.
8. **Confirmar con renombrados atómicos, en este orden:**
   1. `rename(workshell.db.rotating → workshell.db)`, `fsync` de la carpeta;
   2. `rename(vault.json.rotating → vault.json)`, `fsync` de la carpeta.

   Entre los dos renombrados, la base ya está con `DEK₂` y el vault aún con `DEK₁`: ese estado intermedio lo resuelve la recuperación (§6).
9. **Limpieza:** borrar `-wal`/`-shm` antiguos, borrar `DEK₁` de memoria, quitar el campo `rotation`, registrar el evento `dek_rotated` en el historial y conservar la carpeta de copia hasta el siguiente arranque correcto, o 7 días.

## 5. Copias de seguridad necesarias

- **Automática antes de rotar**, siempre, con el mismo formato que la copia de seguridad cifrada de Ajustes (ADR-44): `sqlcipher_export` con la misma clave, `user_version`, `vault.json` y `known_hosts`, 0600/0700. Se abre con la contraseña maestra.
- Se recomienda al usuario hacer además su propia copia antes (botón en el mismo diálogo).
- **Aviso:** las copias de seguridad anteriores siguen cifradas con `DEK₁`. Si la razón de rotar es que `DEK₁` puede estar expuesta, esas copias también lo están; el diálogo lo dice y ofrece borrarlas.

## 6. Recuperación ante interrupciones

Al arrancar, antes de pedir la contraseña, la aplicación inspecciona la carpeta de datos:

| Lo que encuentra | Significa | Qué hace |
|---|---|---|
| `*.rotating` sin renombrar | Corte en los pasos 3 a 7 | Borra los `*.rotating`. Base y vault originales intactos. Se informa: «La renovación de la clave no terminó; no se ha cambiado nada». |
| `vault.json.rotating` y la base ya renombrada | Corte en el paso 8.2 | Con la contraseña: si la base abre con la DEK de `vault.json.rotating` (huella `to`), se completa el renombrado. Si abre con la del `vault.json` actual, se borra el `.rotating`. |
| `vault.json` con campo `rotation` | Corte en el paso 9 | Se repite la limpieza. |
| Nada abre | No debería ocurrir | Se ofrece restaurar `rotation-<marca>/` (paso 2) tras comprobar que abre; nunca se borra nada automáticamente. |

La regla es que siempre existe un par (vault, base) coherente en disco: el original hasta el paso 8.1, el nuevo después, y la copia de §5 en todo momento.

## 7. Prevención de corrupción de la base

- Nunca se re-cifra «en su sitio» con `PRAGMA rekey`. Ese comando reescribe la base página a página y, si se interrumpe, mezcla páginas de las dos claves. Se usa una base nueva y `rename`.
- Todo se escribe con `fsync` del archivo y de la carpeta. Los renombrados son atómicos porque todo está en el mismo sistema de archivos (la carpeta de datos).
- Sesiones, transferencias, monitor y temporizadores se detienen y el almacén se cierra antes de empezar: ningún otro escritor toca la base.
- Al terminar se ejecutan `integrity_check` y la comprobación de recuentos y descifrado (paso 6). Si algo falla, no se confirma.
- Los errores de descifrado de una fila abortan la operación: es preferible no rotar a perder un secreto.

## 8. Migración transaccional

- El paso 5 se hace en **una transacción SQLite** sobre la base nueva: o se re-cifran todas las filas o ninguna.
- La «transacción» entre los dos archivos (base y vault) se resuelve con el orden de renombrados y la recuperación de §6, porque el sistema de archivos no ofrece transacciones entre archivos.
- `vault.json` sube su versión de formato solo si cambia su estructura. El campo `rotation` es opcional y las versiones anteriores lo ignoran. Bajar a una versión anterior tras rotar funciona, porque la base y el vault siguen el mismo formato.
- Si la rotación coincide con una migración de esquema pendiente, primero se migra (con su propia copia), se verifica y después se rota. Nunca ambas cosas a la vez.

## 9. Pruebas de integridad previstas para la 1.x

1. **Unidad:** la rotación con N secretos y M órdenes conserva todos los textos. `DEK₁` ya no abre la base nueva y `DEK₂` sí.
2. **Interrupción en cada paso:** inyección de fallo (`panic` o `kill`) tras cada uno de los pasos 2 a 9 y arranque posterior. La aplicación siempre abre con la contraseña, ningún secreto se pierde y no queda ningún `*.rotating` tras la recuperación.
3. **Fila manipulada:** un secreto con el AAD alterado aborta la rotación sin cambiar nada.
4. **Sin espacio en disco** (sistema de archivos pequeño de prueba): aborta limpio.
5. **Contraseña equivocada:** no empieza.
6. **Base grande** (100 000 eventos y 10 000 órdenes): tiempo medido y aviso en el diálogo si pasa de 10 s.
7. **E2E:** rotar desde Ajustes, reiniciar, conectarse con una contraseña guardada y abrir una copia de seguridad posterior.
8. ***Fuzzing*** del lector de `vault.json` con el campo `rotation`.
9. **Revisión de seguridad** específica antes de publicar la versión que la incluya.

## 10. Alcance y estimación

Unos 3–4 días de trabajo con pruebas. Afecta a `sshm-vault` (generar y envolver la DEK nueva, campo `rotation`), `sshm-storage` (base nueva y re-cifrado), `state.rs` (detener servicios y recuperación al arrancar) y la interfaz (diálogo y textos en 8 idiomas). No cambia el formato de los datos para quien no rote.
