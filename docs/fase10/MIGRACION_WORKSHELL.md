# De SSH Manager a WorkShell: procedimiento de migración (0.11.0)

Desde la versión 0.11.0 la aplicación se llama **WorkShell**. Hasta la 0.10.0 se llamaba **SSH Manager**. El cambio es solo de identidad: no hay funciones nuevas ni cambios de funcionamiento. Decisión técnica: ADR-50 en `docs/fase1/TECHNICAL_DECISIONS.md`.

## 1. Qué cambia

| | SSH Manager (≤ 0.10.0) | WorkShell (≥ 0.11.0) |
|---|---|---|
| Nombre en menú y ventana | SSH Manager | WorkShell |
| Paquete Debian | `ssh-manager` | `workshell` |
| Orden | `ssh-manager` | `workshell` |
| Identificador | `com.sergioalfaro.sshmanager` | `com.sergioalfaro.workshell` (provisional) |
| Datos | `~/.local/share/ssh-manager/` | `~/.local/share/workshell/` |
| Base de datos | `ssh-manager.db` | `workshell.db` |
| Registros | `~/.local/state/ssh-manager/logs/` | `~/.local/state/workshell/logs/` |
| Caché | `~/.cache/ssh-manager/` | `~/.cache/workshell/` |
| Documentación instalada | `/usr/share/doc/ssh-manager/` | `/usr/share/doc/workshell/` |

**Lo que no cambia:**

- las conexiones, los grupos y los favoritos;
- las configuraciones de port knocking;
- las contraseñas y frases de paso guardadas (cifradas);
- la contraseña maestra;
- el historial de actividad y el de órdenes;
- las preferencias, los ajustes y las claves de servidor aceptadas.

## 2. Actualizar (paso a paso)

1. **Cierra SSH Manager.** Si sigue abierto, WorkShell aplaza la migración al siguiente arranque, pero lo más limpio es cerrarlo.
2. **Instala el paquete nuevo:**
   ```
   sudo apt install ./workshell_0.11.0_amd64.deb
   ```
   APT retira automáticamente el paquete `ssh-manager`, porque WorkShell lo declara en `Conflicts` y `Replaces`. En el menú queda una sola entrada: WorkShell. En este paso **no se toca ningún dato del usuario**.
3. **Abre WorkShell.** En el primer arranque, antes de abrir nada:
   - renombra `~/.local/share/ssh-manager` a `~/.local/share/workshell` (lo mismo con `state` y `cache`) y deja en el nombre antiguo un **enlace simbólico** que apunta al nuevo;
   - renombra `ssh-manager.db` (y sus archivos `-wal` y `-shm`) a `workshell.db`.

   No se copia ni se borra nada. El renombrado es atómico.
4. **Desbloquea con tu contraseña maestra de siempre.** En Ajustes → Datos verás las carpetas nuevas y la nota «Datos heredados de SSH Manager».

Resultado en disco:

```
~/.local/share/workshell/          (0700) vault.json, workshell.db, known_hosts, prefs.json
~/.local/share/ssh-manager -> workshell
~/.local/state/workshell/logs/
~/.local/state/ssh-manager -> workshell
~/.cache/workshell/
~/.cache/ssh-manager -> workshell
```

Los enlaces con el nombre antiguo son inofensivos: ocupan unos bytes y mantienen funcionando cualquier script o atajo que use las rutas anteriores. Se pueden borrar a mano (solo el enlace, no la carpeta `workshell`).

## 3. Casos especiales

| Situación | Qué hace WorkShell |
|---|---|
| SSH Manager está abierto al arrancar WorkShell | No mueve nada. Usa las carpetas antiguas tal cual y migra en el siguiente arranque |
| Ya existen `~/.local/share/workshell` y `~/.local/share/ssh-manager` como carpetas reales | No toca ninguna. Usa la suya y muestra la antigua en Ajustes → Datos como «Datos de SSH Manager sin tocar». Nunca mezcla ni sobrescribe |
| El renombrado falla (por ejemplo, carpetas en sistemas de archivos distintos) | Sigue usando las carpetas antiguas, sin copiar. El motivo queda en el registro |
| Existen `workshell.db` y `ssh-manager.db` | Usa `workshell.db`. La otra no se toca y se muestra en Ajustes → Datos |
| El arranque se interrumpe a mitad del renombrado de la base | El siguiente arranque lo completa: los archivos `-wal` y `-shm` se renombran antes que la base |
| Se restaura una copia de seguridad de SSH Manager (con `ssh-manager.db`) | Copia los tres archivos en la carpeta de datos. Si no hay `workshell.db`, WorkShell renombra el archivo al arrancar |
| Datos en una carpeta propia (`SSHM_DATA_DIR`) | La carpeta se respeta. Solo se renombra el archivo de la base |

## 4. Volver a SSH Manager (no recomendado)

SSH Manager 0.10.0 encuentra sus carpetas a través de los enlaces, pero busca `ssh-manager.db`. Para volver:

1. Cierra WorkShell.
2. En `~/.local/share/workshell/`, renombra `workshell.db` a `ssh-manager.db` (y `workshell.db-wal`/`-shm`, si existen, a `ssh-manager.db-wal`/`-shm`).
3. Instala el paquete `ssh-manager`, que retirará `workshell`.

Volver a WorkShell después repite la migración del archivo de la base automáticamente.

## 5. Desinstalar

- `sudo apt remove workshell` y `sudo apt purge workshell` eliminan solo los archivos del paquete. **Tus datos se conservan** en `~/.local/share/workshell` (y los enlaces antiguos).
- Para borrar los datos de verdad usa Ajustes → Seguridad → Restablecer WorkShell. Otra opción es borrar a mano las carpetas `workshell` y los enlaces `ssh-manager`.

## 6. Comprobaciones realizadas

Ver `docs/fase10/INFORME_WORKSHELL.md`. Resumen de lo comprobado:

- prueba de integración `tests_rename` (datos completos de SSH Manager migrados y abiertos);
- pruebas unitarias de `migration.rs` (cada caso de la tabla anterior);
- `scripts/upgrade-test.sh` de `ssh-manager` 0.10.0 y 0.9.1 a `workshell` 0.11.0, con instalación, migración, desinstalación, reinstalación y purga;
- batería E2E completa con el binario `workshell`.
