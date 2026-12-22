# Widgets externos

[English](WIDGETS.md)

Un widget externo es una carpeta con un programa tuyo. El programa escribe una
«tarjeta» (una línea de JSON) y Norbanner la dibuja en el escritorio con tu
tema, tu color y tu fondo. Sirve cualquier lenguaje que pueda escribir texto:
PowerShell, Python, Rust, Node…

> Un widget externo se ejecuta con tus permisos, como cualquier programa.
> Pon en la carpeta solo los que sean de confianza.

## El primero, en dos minutos

El ejemplo cuenta los vasos de agua del día. Copia
[`widgets/example`](../widgets/example) a la carpeta de widgets, desde la raíz
del repositorio:

```powershell
Copy-Item -Recurse widgets\example "$(New-Item -ItemType Directory -Force "$env:APPDATA\Norbanner\widgets")\water"
```

Luego, clic derecho en el escritorio → **Añadir widget** → **Water glasses**.
«Más widgets…», en ese mismo menú, abre la carpeta.

*Editar escritorio* los ofrece también, como extras encima de su barra.
Configuración → **Plugins y widgets externos** enseña los que hay y permite usar
otra carpeta.

## Qué hay en la carpeta

```
%APPDATA%\Norbanner\widgets\
└─ water\              el nombre es cosa tuya
   ├─ widget.json      qué programa es y qué se puede elegir
   └─ water.ps1        el programa
```

### `widget.json`

| Campo | Qué es |
|---|---|
| `program` | **Obligatorio.** Un archivo de la carpeta (`reloj.exe`) o un programa que Windows encuentre por su nombre (`powershell.exe`, `python.exe`). |
| `name` | El nombre en el menú. Si falta, el de la carpeta. |
| `description` | Qué hace, en pocas palabras. La enseña Configuración. |
| `args` | Lista de argumentos para el programa. |
| `size` | Tamaño al añadirlo: `[ancho, alto]`. Después se puede cambiar. |
| `styles` | Formas de verse: `[{"id": "quote", "name": "Frase", "size": [400, 200]}]`. La primera es la inicial; `size` es opcional. Salen en el menú **Estilo** si hay más de una. |
| `options` | Cosas que se encienden y apagan: `[{"id": "meta", "name": "Mostrar la meta", "on": true}]`. Salen en el menú **Mostrar**; `on` dice si empieza encendida. |
| `stay` | `true` si el programa se queda abierto (ver más abajo). |

## Qué recibe el programa

Norbanner lo abre en su propia carpeta, sin ventana, con estas variables de
entorno:

| Variable | Contenido |
|---|---|
| `NORBANNER_STYLE` | El `id` del estilo elegido. |
| `NORBANNER_OPTIONS` | Los `id` de las opciones encendidas, separados por comas; `none` si no hay ninguna. |
| `NORBANNER_ACTION` | La `action` de lo que se ha pulsado. Vacía si se abre porque toca. |

## Qué escribe: la tarjeta

Una tarjeta es **una sola línea** de JSON en UTF-8 por la salida estándar:

```json
{"again": 15, "rows": [{"text": "Hola", "size": "big"}, {"text": "mundo", "color": "soft"}]}
```

- `rows`: las filas, de arriba abajo (32 como mucho).
- `again`: en cuántos minutos volver a abrir el programa. Si falta, solo se
  abre al pulsar algo o al iniciar Norbanner.

El programa puede escribir varias tarjetas: cada una sustituye a la anterior.
Así puede enseñar primero lo que tiene guardado y luego lo que traiga de la red.

### Filas de texto

| Campo | Valores |
|---|---|
| `text` | El texto. |
| `size` | `small`: una línea pequeña. `normal` (si falta) y `big`: un párrafo. `huge`: una línea tan grande como quepa. Los tres últimos se reparten el sitio que dejan las demás filas y encogen hasta caber. |
| `color` | `normal` (si falta), `soft` (apagado), `accent` (el color del widget) o `error`. |
| `center`, `bold` | `true` para centrar o poner en negrita. |
| `lang` | `ja`, `ko`, `zh` o `zh-Hans`, para que los caracteres chinos se dibujen como en ese idioma. |

### Filas de lista

Una fila con `on`, `detail` o `action` es un elemento de lista:

```json
{"text": "Auriculares", "on": true, "detail": "85 %", "action": "conectar:1"}
```

- `on`: un punto encendido o apagado delante.
- `detail`: un texto a la derecha.
- `action`: lo que recibe el programa al pulsar la fila.

### Botones

```json
{"buttons": [{"text": "Repasar", "action": "repasar"}, {"text": "Ya lo sé", "action": "ya", "main": true}]}
```

`main` rellena el botón con el color del widget.

Si no cabe todo, se dejan fuera los últimos elementos de la lista; los botones de
debajo se quedan. Pon primero lo importante.

## Cuándo se abre y se cierra

- **Al pulsar algo**, el programa se abre de nuevo con `NORBANNER_ACTION` y
  la tarjeta que escriba sustituye a la que había. Hasta que termina, no se
  atienden más pulsaciones de ese widget.
- **Con el escritorio tapado** en todas las pantallas (un juego, una ventana
  maximizada) no se abre nada. Lo pendiente se abre al volver a verse.
- **Tiene un minuto** para terminar, salvo con `stay`. Después se cierra.
- **Si falla**, el widget dice por qué y lo intenta de nuevo en 10 minutos.
- **Con Norbanner** se cierran también sus programas y lo que estos abrieran.
- En **Rendimiento máximo**, `again` nunca es menor de 5 minutos.

### Programas que se quedan abiertos (`"stay": true`)

Para lo que cambia sin avisar cuándo, como un dispositivo que se conecta. El
programa escribe una tarjeta cada vez que algo cambia. Ten en cuenta que:

- Se cierra sin aviso cuando el escritorio lleva 30 segundos tapado y se abre
  otra vez al verse. Guarda lo que importe en cuanto cambie.
- Las pulsaciones llegan a **otra** copia del programa, abierta solo para eso.
- Espera avisos del sistema; no preguntes en bucle. Mientras espera, no
  debería gastar CPU.
- Vacía la salida tras cada tarjeta (`flush`), o no llegará hasta el final.
- Norbanner lee 5 tarjetas por segundo como mucho.

## Que no gaste

En reposo, un widget externo no gasta nada en Norbanner. Lo que gasta es tu
programa:

- Pide `again` tan tarde como puedas. Si algo cambia a medianoche, calcula los
  minutos que faltan.
- Un `.exe` pequeño tarda unos 20 ms de CPU en abrirse. PowerShell y Python
  tardan bastante más: para algo de cada minuto, mejor un `.exe`.
- Si usas la red, guarda la respuesta y enséñala antes de volver a preguntar.

## Probarlo sin Norbanner

Desde la carpeta del widget:

```powershell
$env:NORBANNER_OPTIONS = 'goal'; $env:NORBANNER_ACTION = 'more'; powershell -NoProfile -ExecutionPolicy Bypass -File water.ps1
```

Tiene que salir una línea de JSON. En el escritorio, el clic derecho sobre el
widget tiene **Actualizar**, que relee `widget.json` y abre el programa otra
vez, y **Abrir su carpeta**.

| Si ves… | Mira… |
|---|---|
| El widget no sale en el menú | Que `widget.json` esté en su carpeta y sea JSON válido. |
| `The program ended without printing a card` | Que el programa escriba algo cuando `NORBANNER_ACTION` está vacía. |
| `expected value at line 1` | Que solo escriba tarjetas; los avisos, por la salida de errores. |
| `EOF while parsing` | Que la tarjeta vaya en una sola línea. |
| Tildes raras o `invalid unicode` | Que escriba en UTF-8. |
