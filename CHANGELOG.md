# Changelog / Cambios

Each release lists its changes in English and in Spanish. The release workflow
copies the section of the version being published into the GitHub release.

Cada versión lista sus cambios en inglés y en español. El flujo de publicación
copia la sección de la versión que se publica a la release de GitHub.

## [0.1.94]

### English

- **Fork updater configuration**: updates for this build are checked against the RustamovAkrom/Norbanner releases and verified with the fork's Tauri updater public key.

### Español

- **Configuración del actualizador del fork**: esta versión busca las actualizaciones en las publicaciones de RustamovAkrom/Norbanner y las verifica con la clave pública del actualizador Tauri del fork.


## [0.1.93]

### English

- **Restored the original multi-section Dashboard**: brought back the full Dashboard layout and section navigation that were missing from the previous released build.
- **Much lighter while music plays**: the neon frame and the bar used to follow the music by redrawing whole screens 30 times a second, which kept a CPU core busy (7–15% of the machine). They now follow it at 15 frames a second on the Balanced profile (8 on Max performance; Visual keeps 30), and the profile picture's heartbeat beats every 3.5 s instead of every 1.4 s.
- **Drag from the desktop to pin works**: programs and shortcuts dragged from the desktop onto the bar are pinned (or put in the app folder under the pointer); the bar lights up while you hold them over it.
- **Readable dashboard meters**: the CPU, memory and disk percentages are bigger, in the text colour and never cut off; the card is a little wider and the GB amounts clearer.
- **The app's name centred after swapping**: with the app icons and the name swapped, the name sits in the middle of the gap between the bar's edge and the icons, not against the edge.

### Español

- **Se restauró el panel original con varias secciones**: vuelve el diseño completo del panel y la navegación por secciones que faltaban en la versión publicada anteriormente.
- **Mucho más ligero con música**: el marco neón y la barra seguían la música redibujando las pantallas enteras 30 veces por segundo, lo que mantenía ocupado un núcleo de la CPU (7–15 % del equipo). Ahora la siguen a 15 fotogramas por segundo en el perfil Equilibrado (8 en Máximo rendimiento; Visual mantiene 30), y el latido de la foto de perfil late cada 3,5 s en vez de cada 1,4 s.
- **Arrastrar desde el escritorio para anclar ya funciona**: los programas y accesos directos arrastrados desde el escritorio a la barra se anclan (o van a la carpeta de apps bajo el puntero); la barra se ilumina mientras los mantienes encima.
- **Medidores del panel legibles**: los porcentajes de CPU, memoria y disco son más grandes, en color de texto y nunca se cortan; la tarjeta es un poco más ancha y los GB se leen mejor.
- **El nombre de la app centrado tras el intercambio**: con los iconos y el nombre intercambiados, el nombre queda en medio del hueco entre el borde de la barra y los iconos, no pegado al borde.

