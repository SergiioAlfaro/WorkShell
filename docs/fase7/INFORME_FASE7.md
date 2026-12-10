# Informe de la Fase 7 — Configuración y pulido (0.8.0)

> **Nota histórica (0.11.0):** cuando se escribió este documento el proyecto se llamaba **SSH Manager**; desde la versión 0.11.0 se llama **WorkShell**. Los nombres de paquetes, archivos, rutas y comandos que aparecen aquí son los de entonces (por ejemplo, `ssh-manager_0.9.0_amd64.deb` o `~/.local/share/ssh-manager`). La correspondencia actual está en `docs/fase10/MIGRACION_WORKSHELL.md`.

Fecha: 10-12-2026 · Estado: **aprobada el 10-12-2026** (RNF-12 reformulado a < 280 MiB, opción b)

## 1. Resumen

La Fase 7 completa los ajustes, el Panel, los idiomas y la accesibilidad, y mide el rendimiento. Novedades para el usuario:

- **Panel personalizable:** se pueden ocultar, mostrar, reordenar y restablecer las tarjetas, y se conserva tras reiniciar. Tiene tarjeta de estado de servidores con la última muestra del monitor, acciones rápidas y transferencias.
- **Ajustes completos**, con índice de secciones. Terminal: tipo de letra, tamaño, líneas de historial, cursor, parpadeo y colores, con vista previa y aplicados al momento. También notificaciones y «Datos en este equipo»: rutas y tamaños, **copia de seguridad cifrada** y **exportar conexiones sin secretos**.
- **Notificaciones del escritorio** al terminar o fallar una transferencia y al caerse una conexión, solo con la ventana sin foco.
- **Ayuda / Acerca de:** primeros pasos, tabla de atajos, versión y lista de 458 paquetes Rust y 64 de JavaScript con su licencia. Nuevos atajos **F1** (ayuda) y **Ctrl+,** (ajustes).
- **8 idiomas completos:** en, es, ca, gl, eu, fr, it y pt-PT, con 903 textos cada uno.
- **Accesibilidad WCAG 2.1 AA** comprobada con axe-core en todas las pantallas y en los dos temas, más contraste de los tokens y recorrido con teclado.
- **Menos memoria y JavaScript:** WebKit sin composición acelerada y carga diferida de páginas, terminal e idiomas.

## 2. Criterios de aceptación

| Criterio (ROADMAP F7) | Estado | Evidencia |
|---|---|---|
| Los 8 idiomas sin claves faltantes; euskera y francés sin cortes | ✅ | `i18n.test.ts` (mismas claves y marcadores que el inglés). `e2e/phase7.mjs` recorre las 8 pantallas en eu y fr a 1024×640 sin desbordes, textos ni desplegables cortados. Capturas en `capturas/`. |
| axe sin incumplimientos AA; navegación con teclado | ✅ | 0 incumplimientos en 25 auditorías: 8 pantallas × 2 temas, 3 pantallas de incorporación, desbloqueo, formulario de conexión e historial de comandos (ambos temas) y Panel en edición. Con Tab, cada parada muestra el anillo de foco (`phase7-e2e.json`). |
| Contraste AA de todos los tokens en ambos temas | ✅ | `npm run contrast` en CI: 108 pares (`contraste.json`). |
| Objetivos de memoria y arranque | ⚠️ Parcial | Arranque e RNF-13 cumplidos; **RNF-12 en reposo no** (ver §4). |
| Prueba de usabilidad con 2 principiantes | ⏳ Os toca a vosotros | Guion, tareas y hoja de resultados en `PRUEBA_USABILIDAD.md`. |
| Panel: ocultar, mostrar y reordenar persiste tras reiniciar | ✅ | `e2e/phase7.mjs`, apartado 6. |

Requisitos cubiertos: RF-CONN-13, RF-TERM-09, RF-MON-06, RF-DASH-01/02, RF-CFG-03/07/08/09, RF-UI-04/05/06.

## 3. Lo que encontró la auditoría y se corrigió

La auditoría no fue un trámite: encontró problemas reales. Todos están corregidos (ADR-45):

1. **Bordes de campos casi invisibles** (1,3:1). Nuevo token `--c-control-border`, con 3:1 o más en los dos temas.
2. **Texto de estado sobre su propio tinte por debajo de 4,5:1** en el tema claro (avisos, errores). Se han oscurecido aviso, error, información y conectado del tema claro.
3. **La lista de conexiones no se podía usar con teclado:** las filas eran `div` con clic. Ahora cada fila es un botón, y la estrella de favorito es un botón aparte.
4. **Pestañas de terminal** con botones dentro de la pestaña:
   - siguen el patrón ARIA: flechas para cambiar de pestaña, Supr para cerrar y F2 para renombrar, con `aria-keyshortcuts`;
   - la X es solo para el ratón y tiene 24 px;
   - las acciones quedan fuera del `tablist`.
5. **Colores ANSI ilegibles sobre fondo claro** (verde claro 3,3:1). xterm usa `minimumContrastRatio: 4.5`, que ajusta el color en pantalla sin cambiar lo que envía el servidor.
6. **Lista de archivos:**
   - `aria-sort` sobre un botón (no permitido): el orden se anuncia con texto oculto, traducido a los 8 idiomas;
   - `listbox` vacío cuando la carpeta no tiene elementos.
7. **Ayuda:** la zona de licencias se desplazaba pero no recibía foco. **Historial:** un enlace solo se distinguía por el color, y los campos de fecha no mostraban el foco en WebKit.
8. **Cortes en francés y euskera a 1024 px:**
   - el selector de servidor de Transferencia cedía espacio a la palabra «Distant»;
   - el índice de Ajustes estrechaba los desplegables, así que ahora se oculta por debajo de 1280 px;
   - «JetBrains Mono (barnean)» no cabía y el desplegable ocupa las dos columnas.

## 4. Rendimiento (medido, sin redondear a favor)

Entorno: Xvfb con llvmpipe (renderizado por software), 2 núcleos. PSS medida como root, porque el proceso no es *dumpable* y su propio usuario no puede leer su memoria.

| Medida | Objetivo | Resultado | |
|---|---|---|---|
| Arranque hasta la pantalla de desbloqueo (mediana de 3, incluye WebDriver) | < 2 s (RNF-10) | **1,05 s** | ✅ |
| Desbloqueo (Argon2id + primera pantalla) | — | 1,0 s | |
| Memoria en reposo, desbloqueada, sin sesiones | < 180 MiB (RNF-12) | **259 MiB** (app 112, WebKitWebProcess 126, red 20) | ❌ |
| 5 terminales activas + 1 transferencia | < 350 MiB (RNF-13) | **337 MiB** | ✅ |
| JavaScript inicial | — | 1033 KB → 565 KB | |
| Historial: búsqueda de texto común en 100 000 eventos | < 300 ms | ~200 ms (mediana) | ✅ |

**Lo que se hizo para la memoria:** composición de WebKit desactivada y caché mínima (de 318 a 263 MiB en reposo, ADR-43), y carga diferida de páginas, xterm e idiomas.

**Por qué no se llega a 180:** solo WebKitGTK y JavaScriptCore ya ocupan unos 75 MiB. En este entorno, Mesa/LLVM (llvmpipe) suma unos 52 MiB repartidos entre procesos, y con GPU real eso debería bajar. **Necesito una decisión vuestra** (ver §8).

## 5. Seguridad

- Copia de seguridad:
  - la base se copia con `sqlcipher_export` hacia una base con **la misma clave**, sin pasar por texto plano;
  - va acompañada de `vault.json`, el `known_hosts` propio y un `README.txt`;
  - carpeta 0700 y archivos 0600;
  - prueba automática: sin cabecera SQLite en claro y sin la contraseña guardada dentro; se reabre con la misma clave (`tests_phase7`).
- Exportar conexiones: JSON 0600 sin contraseñas, frases de paso ni claves (prueba unitaria y E2E).
- Notificaciones: el permiso se pide al activarlas, nunca al arrancar, y el texto no lleva rutas ni nombres de archivo.
- Dependencias: ayer se publicó RUSTSEC-2026-0662 (`p521`, posible fuga de claves con firmas *prehash*); se actualizó a `p521 0.14.1` y `ecdsa 0.17.1`. `cargo audit`, `cargo deny` y `npm audit`: sin vulnerabilidades (quedan avisos de crates sin mantenimiento ya aceptados).

## 6. Pruebas ejecutadas

| Conjunto | Resultado |
|---|---|
| `cargo test --workspace` (con servidores SSH reales) | 252 correctas |
| Fase 5b, Fase 6 y servidores del monitor (Docker) | 5 + 8 + 3 correctas |
| OpenSSH real (`sshm-ssh --ignored`) | 2 correctas |
| vitest | 32 correctas (nuevas: disposición del Panel y lista de atajos) |
| `clippy -D warnings`, `rustfmt`, `tsc`, ESLint, contraste | sin avisos |
| E2E Fase 7 (`e2e/phase7.mjs`) | **87/87** |
| E2E de regresión: smoke, conexiones, terminal, transferencias, 5b, monitor e historial | 17, 18, 67, 29, 16 y 33 correctas |
| `.deb` 0.8.0: instalar, root rechazado, arranque sin privilegios, permisos, desinstalar | correcto |

Todas las E2E se ejecutan como el usuario sin privilegios `tester` con el *sandbox* de WebKit activo.

Durante la regresión, `transfer5b` falló porque el disco del entorno de pruebas se llenó (archivos de 1,5 GB acumulados de ejecuciones anteriores). Tras limpiarlo pasó 16/16. Además, la prueba ahora muestra el motivo de cada transferencia fallida.

Ajustes en pruebas anteriores, por cambios intencionados:
- `connections.mjs` busca la fila por su nuevo botón;
- `terminal.mjs` acepta el color ajustado por `minimumContrastRatio`;
- la prueba de 100 000 eventos usa la mediana de 3 ejecuciones.

Además, la búsqueda de texto evalúa ahora FTS una sola vez por consulta, y con 100 000 eventos coincidentes bajó de unos 320 ms a unos 200 ms en este equipo.

## 7. Desviaciones y riesgos nuevos

- **RNF-12 no cumplido** en el entorno de medida (§4).
- **Traducciones sin revisión nativa:** ca, gl, eu, fr, it y pt las escribí yo. Están completas y verificadas en forma (claves, marcadores, plurales, que quepan), pero conviene que las revise alguien nativo, sobre todo euskera y gallego.
- La X de las pestañas de terminal ya no recibe el foco: con teclado se cierra con Supr o Ctrl+Mayús+W, como recomienda el patrón ARIA.
- Hay textos que se acortan con puntos suspensivos sin `title` (por ejemplo, la línea de sistema del monitor o algunos nombres largos en tarjetas estrechas). No es un incumplimiento AA y el texto completo está en la pantalla de detalle. Lo dejo anotado para la Fase 8.

## 8. Lo que necesito de vosotros

1. **Aprobar la Fase 7** o indicar cambios.
2. **RNF-12:** elegid una de estas opciones:
   - (a) medirlo en el hardware de referencia (Q-08) con GPU real antes de decidir;
   - (b) reformularlo a **< 280 MiB en reposo**, que es alcanzable con WebKitGTK, manteniendo RNF-13 (< 350 MiB), que sí se cumple. **Propongo (b).**
3. **Prueba de usabilidad** con 2 principiantes según `PRUEBA_USABILIDAD.md`, y enviadme las hojas.
4. **Revisión nativa de las traducciones** (eu y gl sobre todo).
5. Pendientes de antes: validación en Debian 13 y Alpine, y datos de Q-07 (licencia, mantenedor, URL) y Q-08.

## 9. Cómo verificarlo

```sh
sudo apt install ./ssh-manager_0.8.0_amd64.deb
# Pruebas (desde las fuentes):
npm ci && npm run contrast && npm test
cargo test --workspace
scripts/test-servers.sh up && npx tauri build --no-bundle
xvfb-run -a -s '-screen 0 1600x1000x24' node e2e/phase7.mjs target/release/ssh-manager
```

Archivos de esta fase: `docs/fase7/` (este informe, `PRUEBA_USABILIDAD.md`, `capturas/`, `phase7-e2e.json`, `contraste.json`), ADR-43 a ADR-45 en `docs/fase1/TECHNICAL_DECISIONS.md`.
