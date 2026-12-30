# Arquitectura

BetterCampus Desktop tiene tres capas. La interfaz React nunca habla con la red: todo pasa por comandos Tauri, que son adaptadores finos sobre el crate `bc-core`, donde vive la lógica.

```
┌──────────────────────────────────────────────────────────────┐
│ Interfaz React (src/)                                        │
│   pages/ · components/ · lib/api.ts (invoke tipado)          │
│   TanStack Query (datos) · Zustand (estado de UI)            │
└───────────────▲──────────────────────────────┬───────────────┘
                │ eventos bc://progress        │ invoke(cmd, args)
┌───────────────┴──────────────────────────────▼───────────────┐
│ Shell Tauri (src-tauri/)                                     │
│   commands/* · state.rs (Db, SiaService, cliente HTTP, OAuth)│
└──────────────────────────────┬───────────────────────────────┘
                               │ llamadas directas
┌──────────────────────────────▼───────────────────────────────┐
│ bc-core (crates/bc-core/)                                    │
│   sia · scheduler · academic · curriculum · integrations     │
│   storage (SQLite) · model · week                            │
└──────────────────────────────┬───────────────────────────────┘
                               │ HTTPS (reqwest + rustls)
        SIA · LosEstudiantes · API de cupos · Google Calendar
```

## bc-core

| Módulo | Responsabilidad |
| --- | --- |
| `model` | Tipos de dominio: `Course`, `Group`, `Session`, `CareerRef`, `Typology`, `CoursePrereqs` |
| `week` | `WeekMask`: la semana como bitset de franjas de 10 minutos (7 × 144 bits) |
| `sia` | Sesión ADF con el catálogo público del SIA, parsers HTML y operaciones masivas |
| `scheduler` | Modelo `Schedule`/`Selection` y el generador de horarios |
| `academic` | Parser de la historia académica y calculadoras de promedio |
| `curriculum` | Grafo de prerrequisitos, estados según la historia y layout por capas (`curriculum/layout.rs`: columna por la cadena de prerrequisitos más larga, orden que reduce los cruces de flechas y un puesto en cada columna para las flechas que la atraviesan). `src/lib/curriculumLayout.ts` convierte columnas y puestos en píxeles |
| `integrations` | LosEstudiantes, API de cupos, iCalendar y Google Calendar |
| `storage` | SQLite: ajustes, biblioteca, horarios, historias, planes y caché |
| `error` | `Error` con un `kind` para la interfaz y mensajes ya redactados en español |

### SIA

El buscador público es una página Oracle ADF. Cada clic es un POST de formulario que debe llevar el `javax.faces.ViewState` vigente, y el servidor recuerda en la sesión la carrera y la fila seleccionadas. `SiaSession` vuelve explícito ese estado (`Fresh → OnCareer → OnCourse`):

1. `open`: GET de la página con `taskflowId`, que entrega el ViewState y el `Adf-Window-Id`.
2. Desplegables en cascada: un POST por nivel. El SIA responde con XML parcial cuyo HTML va en bloques CDATA (`parser::html_of`).
3. `set_career`: recarga el formulario, envía nivel, sede, facultad, plan y tipología (más dos pasos extra para libre elección) y pulsa "Mostrar".
4. `course_page`: selecciona y abre una fila, lee la página y vuelve a la tabla. ADF intercambia las filas 0 y 1 tras la primera navegación, así que el código verifica el código del curso en el título y prueba la fila vecina si no coincide.

Detalles a tener en cuenta:
- El SIA entrega una página de "loopback" JavaScript a navegadores reales, así que el cliente se identifica como `BetterCampus-Desktop/<versión>`.
- La página de una asignatura agrupa por actividad (taller, magistral, laboratorio) y repite cada grupo en todas, solo con las clases de esa actividad. Si publica el semestre en dos periodos, repite además la clase en cada uno. El parser conserva esas partes con el nombre de su actividad; al leer la biblioteca, `model::join_group_parts` deja una entrada por grupo y una sesión por clase semanal, y `model::split_by_activity` da las actividades por separado.
- La sesión expira tras unos minutos sin uso. `SiaService` la reabre y reintenta una vez (macro `with_session!`).
- La descarga de prerrequisitos de un plan completo usa hasta 3 sesiones en paralelo.
- Todos los ids ADF están en `sia/constants.rs`.

### Generador

1. Cada grupo candidato se reduce una vez a un `WeekMask`; dos grupos chocan si sus máscaras se intersectan. Los grupos de una materia con la misma máscara cuentan como una sola opción: la representa el mejor según favoritos y cupos, y los demás salen en `alternatives`. Así cada resultado es un horario distinto.
2. Los filtros (días, franja, bloques personales, cupos, excluidos) se aplican como una máscara de "prohibido". Los grupos fijados ignoran los filtros.
3. Las materias se ordenan por cantidad de candidatos, de menor a mayor (fail-first).
4. Búsqueda en profundidad con la unión de máscaras acumulada y dos podas:
   - Por créditos: se descarta una rama si, tomando primero las materias restantes más baratas, no caben tantas como en la mejor combinación encontrada.
   - Por puntaje: con los `limit` mejores ya guardados (paso 5), se descarta una rama si una cota inferior de su puntaje no mejora al peor guardado. La cota usa que los días con clase, las horas fuera de la jornada y la penalización por cupos solo crecen al agregar materias, que los favoritos crecen como mucho en las materias restantes que tienen uno, y que los huecos de cada día bajan como mucho lo que esas materias pueden llenar ese día. Nunca descarta un horario que habría quedado entre los mejores.

   Si la búsqueda supera 2 segundos, se detiene, devuelve lo mejor encontrado y la interfaz lo avisa.
5. Se conserva un heap acotado con los `limit` mejores según el puntaje: huecos, días con clase, horas fuera de la jornada preferida, favoritos y cupos escasos.
6. Si ninguna combinación incluye todas las materias, se repite permitiendo omitir materias y se maximiza cuántas entran.

Siempre combina grupos completos. Una mezcla de actividades elegida por el estudiante solo participa si está fijada, como un grupo más de su materia.

### Elección por actividades

Un horario guarda una sola selección por materia. Su `groupId` nombra un grupo completo (`1`) o las actividades elegidas (`1 · Taller + 5 · Laboratorio`), así que los créditos y los conteos no dependen de cómo se eligió. Lo resuelven `LibraryCourse::group` en Rust (exportaciones) y `lib/activities.ts` en la interfaz, que deben leer el mismo formato. La columna `by_activity` solo cambia lo que muestra la lista de asignaturas, no los horarios guardados.

### Almacenamiento

Un archivo `bettercampus.db` en el directorio de datos de la app, con migraciones versionadas por `PRAGMA user_version`. Los objetos de dominio se guardan como JSON; las columnas restantes sirven para ordenar y expirar.

| Tabla | Contenido |
| --- | --- |
| `settings` | Ajustes clave → JSON (tema, carrera por defecto, tutoriales vistos…) |
| `courses` | Biblioteca del estudiante: curso, color, fecha de agregado y si elige por actividades |
| `favorites` | Grupos marcados con corazón |
| `schedules` | Horarios con su posición |
| `histories` | Texto original y resultado del parser de la última historia cargada |
| `prereqs` | Prerrequisitos descargados por plan |
| `cache` | Respuestas del SIA y de servicios externos con fecha de expiración |

Al cargar una historia se borra la anterior. SQLite no elimina del archivo lo que se borra, así que al reemplazar o borrar la historia, o al borrar los datos, `Db::scrub` compacta la base y vacía el WAL. En Linux y macOS, la base y sus archivos auxiliares solo los puede leer el usuario (`0600`).

Vigencia de la caché: desplegables 7 días, oferta de una carrera 6 horas, reseñas de profesores 7 días, cupos históricos 12 horas.

## Comandos Tauri

| Área | Comandos |
| --- | --- |
| Sistema | `app_info`, `settings_get`, `settings_set`, `cache_clear`, `data_reset` |
| Catálogo | `catalog_levels`, `catalog_campuses`, `catalog_faculties`, `catalog_plans`, `catalog_courses`, `sia_cancel` |
| Biblioteca | `library_list`, `library_fetch`, `library_refresh`, `library_save_manual`, `library_remove`, `library_set_color`, `library_set_by_activity`, `favorites_toggle` |
| Horarios | `schedules_list`, `schedule_create`, `schedule_save`, `schedule_duplicate`, `schedule_delete`, `schedules_reorder`, `schedules_generate` |
| Historia | `history_parse`, `history_latest`, `history_clear`, `calc_papa_after`, `calc_papi_for`, `calc_max_papa` |
| Plan | `plans_list`, `plan_fetch`, `plan_delete`, `plan_graph` |
| Integraciones | `professor_lookup`, `stats_inscriptions`, `export_ics`, `google_status`, `google_connect`, `google_disconnect`, `google_export` |
| Diagnóstico | `diagnostics_log`, `diagnostics_export` |

Las tareas largas emiten el evento `bc://progress` con `{ task, done, total, current }`. La interfaz lo muestra en el indicador flotante, y `sia_cancel` lo detiene entre peticiones.

`settings_get` y `settings_set` solo aceptan las claves públicas listadas en `commands/system.rs`; los tokens y los datos internos no son accesibles desde la interfaz. Las credenciales de Google y la URL de la API de cupos no son ajustes: se leen de variables de entorno al compilar (`state.rs`).

## Registro

La app escribe un registro de texto con `tauri-plugin-log`, en la carpeta de registros del sistema. Nunca sale del equipo.

| Sistema | Carpeta |
| --- | --- |
| Linux | `~/.local/share/co.com.bettercampus.desktop/logs/` |
| macOS | `~/Library/Logs/co.com.bettercampus.desktop/` |
| Windows | `%LOCALAPPDATA%\co.com.bettercampus.desktop\logs\` |

El archivo se archiva al llegar a 200 KB y se conserva un archivo anterior. Qué se escribe:

- **Inicio de sesión**: versión, sistema y versión del esquema de la base. Si la base no abre, el motivo.
- **Pánicos**: mensaje y ubicación. Las versiones publicadas terminan el proceso al entrar en pánico, y sin esto no dejarían rastro.
- **Comandos**: `call()` en `lib/api.ts` es el único punto por donde pasan todos. Escribe los que fallan (nombre, `kind`, mensaje y duración) y la duración de las tareas largas y de los que tardan más de un segundo. De los comandos que esperan al estudiante (el diálogo de «Exportar diagnóstico», el inicio de sesión de Google) no escribe la duración, porque mide a la persona y no a la app. Nunca los argumentos ni los resultados. Las tareas canceladas no se escriben.
- **Interfaz**: los errores que nadie capturó (`lib/diagnostics.ts`) y los fallos del actualizador.
- **SIA**: sesiones que se reabren, filas que abren otra asignatura y asignaturas que no se pudieron descargar.

La interfaz escribe con `diagnostics_log`, que deja cada mensaje en una sola línea de longitud acotada (`bc_core::diagnostics`). El módulo de cookies se registra solo desde advertencias: en nivel de depuración escribe los identificadores de sesión del SIA.

«Exportar diagnóstico», en Ajustes, llama a `diagnostics_export`: guarda un archivo de texto con la versión, el sistema, la versión del esquema, cuántas asignaturas, horarios y planes hay, si hay una historia cargada, y las últimas 400 líneas del registro, con la carpeta personal cambiada por `~`. No incluye la historia, las notas ni la cuenta de Google. El diálogo de guardar se abre desde Rust: el comando no recibe una ruta de la interfaz. Nada se envía: el estudiante decide a quién le da el archivo.

## Interfaz

- **Rutas** (`App.tsx`, router con hash): `/`, `/planner`, `/progress`, `/curriculum`, `/settings`, `/about`.
- **Datos**: `lib/data.ts` concentra la lógica del editor de horarios (actualización optimista, deshacer, choques). Las páginas no llaman a `api` para mutar horarios directamente.
- **Tema**: los colores son variables CSS (`styles/globals.css`) expuestas como tokens de Tailwind. En SVG y Recharts se usan resueltos con `useThemeColor()`.
- **Tutoriales**: `components/tour/tours.tsx` define los pasos; cada paso apunta a un elemento con `data-tour="…"`. `useAutoTour(id)` lo lanza la primera vez y el estado se guarda en `settings.tours`.
- **Actualizaciones**: `lib/updater.ts` maneja el flujo (buscar, descargar, instalar, reiniciar) con `@tauri-apps/plugin-updater`, y `components/shell/UpdateDialog.tsx` busca al abrir la app. Con el ajuste `autoUpdate`, descarga sin preguntar y registra `onCloseRequested` para instalar al cerrar. La configuración y las llaves están en [RELEASING.md](RELEASING.md#actualizaciones-de-la-app).
- **Modo navegador**: con `npm run dev` fuera de Tauri, `lib/api.ts` redirige las llamadas a `dev/mock.ts`.
