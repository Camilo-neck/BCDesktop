# Changelog

Todos los cambios relevantes del proyecto. El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el versionado, [SemVer](https://semver.org/lang/es/).

## [Sin publicar]

### Agregado

- «Exportar diagnóstico», en Ajustes, guarda un archivo con la versión, el estado de la app y los errores recientes, para adjuntarlo cuando reportes un problema. No incluye tu historia académica ni tus notas, y no se envía a ningún lado: tú decides a quién dárselo.
- La app anota en un registro local los comandos que fallan, los errores de la interfaz y los cierres inesperados. Antes un fallo se mostraba un momento y no quedaba en ninguna parte.
- En las asignaturas con varias actividades (taller, magistral, laboratorio) puedes activar «Elegir actividades por separado» para tomar cada una de un grupo distinto. Viene apagado, se recuerda para cada asignatura y avisa si falta elegir alguna actividad. No sabemos qué asignaturas permiten inscribir grupos distintos: confírmalo antes de inscribir. En las asignaturas que ya tenías guardadas, la opción aparece después de actualizarlas.

### Cambiado

- El mapa del plan de estudios se lee mejor: las flechas ya no pasan por encima de las tarjetas (las que saltan varias columnas pasan entre ellas) y se cruzan menos, y las asignaturas de otros planes aparecen junto a la que las pide en lugar de amontonarse en la primera columna.
- El generador ya no repite el mismo horario con grupos distintos: cada opción es una semana diferente e indica qué otros grupos se dictan a las mismas horas. También es más rápido cuando las asignaturas tienen muchos grupos.

### Corregido

- Las asignaturas que el SIA divide en actividades (taller, magistral, laboratorio), como las Físicas, muestran cada grupo una sola vez y con todas sus clases. Antes, cada actividad aparecía como un grupo distinto y el horario, el generador y las exportaciones solo incluían una parte. Se corrige también en las asignaturas que ya tienes guardadas: revisa tus horarios, porque pueden aparecer choques que antes no se veían, y vuelve a exportarlos si los tienes en un calendario.
- Una clase que el SIA publica en dos periodos del semestre ya no aparece dos veces en el mismo horario, ni se duplica al exportar. Si cambia de salón a mitad de semestre, se muestran los dos.
- «Deshacer», en el aviso que aparece al aplicar una opción del generador, conserva los bloques personales y el nombre del horario que cambiaste después, y «Rehacer» vuelve a aplicar la opción.
- El filtro de grupos de una asignatura encuentra los grupos por el nombre con que aparecen en la lista, como «G1».
- El generador dice cuándo el «Máximo de créditos» deja por fuera una asignatura: la muestra con su motivo, por ejemplo «Supera el máximo de créditos (4 de 3)». Antes solo decía que no había combinaciones posibles. También avisa cuando las asignaturas fijadas superan el máximo entre todas.

### Seguridad

- La app guarda solo la última historia académica que cargaste; antes conservaba todas. Las anteriores se borran al abrir esta versión.
- Al reemplazar o borrar tu historia, o al borrar tus datos, la información ya no queda legible en los archivos de la app.
- En Linux y macOS, otras cuentas del mismo computador ya no pueden leer la base de datos de la app.

## [0.2.1] - 2026-10-16

### Corregido

- «Reemplazar», en el aviso de choque de horario, ya no deshace los cambios hechos mientras el aviso estaba abierto (por ejemplo, un bloque personal agregado) y quita también lo que choque en ese momento.
- En el plan de estudios, elegir en «Otro plan» uno que ya descargaste lo abre al instante en lugar de descargarlo de nuevo. Para traer sus cambios del SIA sigue estando «Actualizar», que ahora muestra que está trabajando y no se puede pulsar dos veces.

## [0.2.0] - 2026-10-16

### Agregado

- La app se actualiza desde GitHub. Al abrirla busca una versión nueva y pregunta si quieres instalarla; la descarga, la instala y se reinicia sola, sin perder tus datos. También puedes buscar actualizaciones desde Ajustes, Acerca de o la paleta de comandos, o activar «Actualizar automáticamente» en Ajustes para que se descarguen sin preguntar y se instalen al cerrar la app. Funciona a partir de esta versión: quien tenga la 0.1.0 debe instalarla a mano una vez.
- El indicador de progreso de las tareas largas se puede minimizar a un círculo en la esquina, con el porcentaje, y al terminar muestra «Listo» por un momento.

### Cambiado

- **Cambio de licencia:** el proyecto pasa de MIT a [PolyForm Noncommercial 1.0.0](LICENSE). El código sigue siendo público, pero cualquier uso comercial requiere autorización previa y por escrito de los mantenedores. Las versiones hasta la 0.1.0 siguen bajo MIT.

### Eliminado

- Se quitó la sección «Integraciones» de Ajustes. Las credenciales de Google Calendar y la URL de la API de cupos ahora se definen solo al compilar la app. Si una versión no las incluye, Google Calendar y el histórico de cupos aparecen como no disponibles.

### Corregido

- Con «Fijar elegidos», el generador ya no deja fuera una materia fijada cuando no caben todas. Si dos materias fijadas se cruzan o el grupo fijado ya no se ofrece, lo indica con el motivo.
- La ventana ya no se congela mientras se procesa la historia académica, se dibuja el plan de estudios, se exporta el calendario o se guardan datos.
- En el plan de estudios, al seleccionar una materia, las demás y sus flechas se atenúan juntas en lugar de desaparecer las materias y quedar flechas sueltas.
- Exportar con una fecha de fin del semestre anterior a la de inicio ya no crea un calendario vacío: la app avisa del error. También avisa si ninguna clase cae entre las fechas.
- Exportar a Google Calendar ya no espera varios segundos para reintentar cuando Google niega el acceso; solo reintenta cuando el error es temporal.
- El tutorial de «Agregar asignaturas» ya se puede avanzar y cerrar, y los clics ya no atraviesan su fondo hacia la ventana de atrás.
- Un clic fuera de la tarjeta ya no salta el tutorial. Al omitirlo, la app indica dónde repetirlo.
- La app ya no parpadea al cambiar de sección, y los datos y gráficos de «Mi avance» ya no parpadean al abrirla.
- El generador de horarios responde casi al instante y muestra las mejores combinaciones posibles. Antes podía tardar minutos con asignaturas de muchos grupos y solo revisaba una parte de las combinaciones. Si el cálculo supera el tiempo límite, muestra las mejores opciones encontradas y lo avisa.
- El indicador de progreso ya no queda escondido detrás de las ventanas (descargar el plan, agregar asignaturas, exportar), y su botón de cancelar funciona aunque haya una ventana abierta.
- Descargar un plan de estudios ya no bloquea la ventana durante la descarga: se cierra al empezar y el progreso sigue en el indicador.
- Si una tarea larga falla a mitad de camino, el indicador de progreso ya no queda pegado en pantalla.
- En «Mi avance», los créditos vistos de más en una tipología (por ejemplo 36 de 33 en libre elección) se siguen mostrando, pero ya no inflan el porcentaje de esa tipología ni la gráfica de avance acumulado.
- La app ya no se congela al pasar el mouse por las opciones del generador de horarios ni por los grupos de la biblioteca.

## [0.1.0] - 2026-10-11

Primera versión de escritorio, construida sobre Tauri 2, React y un núcleo en Rust.

### Agregado

- Planeador de horarios:
  - Catálogo del SIA consultado en cascada (nivel → sede → facultad → plan), incluida la libre elección.
  - Choques visibles antes de agregar y vista previa en la grilla.
  - Varios horarios, bloques personales, favoritos, colores y deshacer/rehacer.
- Generador de horarios con máscaras de bits semanales, filtros (días, franja, créditos, cupos) y orden por huecos, días y jornada. Si no caben todas las materias, maximiza cuántas entran.
- Mi avance: análisis local de la historia académica, avance por tipología, evolución por semestre y calculadoras de P.A.P.A.
- Plan de estudios: grafo de prerrequisitos por capas con búsqueda, zoom y estado según la historia académica.
- Exportación a `.ics` y a Google Calendar (OAuth con PKCE y loopback).
- Reseñas de profesores de LosEstudiantes e histórico de cupos desde la API de BetterCampus.
- Tutoriales guiados por función, paleta de comandos, tema claro/oscuro e instancia única.
- Persistencia local en SQLite con migraciones.
- CI en Linux y Windows; releases para Linux, Windows (NSIS y MSI) y macOS.

[Sin publicar]: https://github.com/Camilo-neck/BCDesktop/compare/v0.2.1...HEAD
[0.2.1]: https://github.com/Camilo-neck/BCDesktop/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/Camilo-neck/BCDesktop/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Camilo-neck/BCDesktop/releases/tag/v0.1.0
