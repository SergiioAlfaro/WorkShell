# Prueba de usabilidad — WorkShell 0.8.0 (Fase 7)

Criterio de aceptación de la Fase 7: **dos personas sin experiencia previa con la aplicación** completan las tareas principales sin ayuda. Esta prueba la tiene que hacer una persona del equipo; no se puede automatizar.

Duración: unos 30 minutos por participante.

## 1. Preparación (10 minutos, una vez)

1. Instala el `.deb` de la Fase 7 en un equipo Debian 12/13 o Ubuntu 24.04 con escritorio.
2. Ten a mano **un servidor SSH de pruebas** al que el participante pueda conectarse con usuario y contraseña. Por ejemplo, uno de los contenedores de `test/ssh-servers` (`alice` / `alice-test-password`, puerto 2201) o una máquina virtual. Anota en un papel:
   - la dirección, el puerto, el usuario y la contraseña;
   - la **huella SHA-256** del servidor (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` en el servidor).
3. En el servidor, crea `~/informe.txt` con cualquier texto.
4. En el equipo, crea `~/Documentos/subir.txt` con cualquier texto.
5. Si WorkShell ya se usó en ese equipo, empieza de cero: Ajustes → Seguridad → Restablecer, o borra `~/.local/share/workshell`.
6. Elige el idioma en el que hará la prueba cada participante (idealmente, el suyo).

## 2. Perfil de los participantes

- Usan un ordenador a diario, pero **no administran servidores** (o lo hacen muy poco).
- No han visto WorkShell.
- Lo ideal: una persona con algo de idea de qué es SSH y otra sin ninguna.

## 3. Instrucciones para la persona que modera

- Lee al participante solo el texto entre comillas de cada tarea. **No señales botones ni expliques la interfaz.**
- Pídele que piense en voz alta.
- Si se bloquea más de **3 minutos**, anota «ayuda» en la hoja, dale la mínima pista y sigue.
- Apunta sobre todo **dónde duda**, qué busca y no encuentra, y qué entiende mal.
- No defiendas la aplicación: cualquier duda es información útil.

Al empezar, di:

> «Vamos a probar una aplicación, no a ti. No hay respuestas incorrectas. Piensa en voz alta mientras la usas. Te leeré una tarea cada vez.»

## 4. Tareas

| # | Lo que lee la persona moderadora | Se considera completada cuando… |
|---|---|---|
| T1 | «Abre WorkShell por primera vez y prepáralo para usarlo. Inventa una contraseña y apúntala en este papel.» | Llega al panel tras crear la contraseña maestra. |
| T2 | «Guarda en la aplicación este servidor (dale el papel con los datos). Llámalo *Pruebas*.» | La conexión aparece en la lista. |
| T3 | «Conéctate a *Pruebas* y abre una terminal. Antes de aceptar nada, comprueba que el servidor es el de este papel.» | Compara la huella (o lo intenta) **antes** de aceptar y la terminal queda abierta. |
| T4 | «En la terminal, escribe `ls` y pulsa Intro.» | Ve el listado. |
| T5 | «Descarga el archivo `informe.txt` del servidor a tu carpeta *Descargas*.» | El archivo está en `~/Descargas`. |
| T6 | «Sube el archivo *subir.txt* de tu carpeta *Documentos* al servidor.» | El archivo está en el servidor. |
| T7 | «Mira cuánta memoria está usando el servidor.» | Encuentra la pantalla de Monitorización remota y lee el valor. |
| T8 | «Marca *Pruebas* como favorito y haz que el panel muestre los favoritos arriba del todo.» | Favoritos es la primera tarjeta del panel. |
| T9 | «Haz que la letra de la terminal sea más grande.» | Cambia el tamaño en Ajustes → Terminal. |
| T10 | «Vas a dejar el ordenador un momento: protege la aplicación sin cerrarla. Luego vuelve a entrar.» | Bloquea (botón o Ctrl+L) y desbloquea. |
| T11 | «Busca cuándo te conectaste por primera vez a *Pruebas*.» | Lo encuentra en Historial (o en el detalle de la conexión). |
| T12 | «Haz una copia de seguridad de todo lo que tiene guardado la aplicación.» | Se crea la carpeta de copia desde Ajustes → Datos. |

## 5. Preguntas finales (2 minutos)

1. Del 1 al 5, ¿qué tan fácil te ha resultado? (1 = muy difícil, 5 = muy fácil)
2. ¿Qué te ha costado más?
3. ¿Hubo algún texto que no entendieras?
4. ¿Te sentiste en algún momento inseguro sobre si estabas haciendo algo peligroso?

## 6. Hoja de resultados

Copia esta tabla una vez por participante.

**Participante:** ____  **Idioma:** ____  **Fecha:** ____  **Sistema:** ____  **Experiencia con SSH:** ninguna / poca / alguna

| Tarea | Completada (Sí / Con ayuda / No) | Tiempo (min) | Dudas, errores y comentarios |
|---|---|---|---|
| T1 Primera configuración | | | |
| T2 Guardar servidor | | | |
| T3 Conectar y verificar huella | | | ¿Comparó la huella antes de aceptar? Sí / No |
| T4 Comando en terminal | | | |
| T5 Descargar archivo | | | |
| T6 Subir archivo | | | |
| T7 Ver memoria | | | |
| T8 Favorito y panel | | | |
| T9 Tamaño de letra | | | |
| T10 Bloquear y desbloquear | | | |
| T11 Buscar en el historial | | | |
| T12 Copia de seguridad | | | |

Facilidad (1–5): ____

Lo que más le costó: ______________________________________________

Textos que no entendió: ___________________________________________

¿Se sintió inseguro en algún momento? _______________________________

## 7. Criterio de aceptación y entrega

- **Se cumple** si cada participante completa **al menos 10 de las 12 tareas sin ayuda**, y ninguno acepta la identidad del servidor en T3 sin haber visto la huella en pantalla.
- Envíame las dos hojas (una foto vale). Convertiré cada problema en una corrección con su prioridad y, si alguno es grave, lo arreglaré antes de cerrar la Fase 8.
