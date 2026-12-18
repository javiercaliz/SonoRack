# Landing de SonoRack

Página estática (HTML + CSS, sin dependencias). Se abre con doble clic en `index.html` o se publica tal cual.

## Antes de publicar

En `index.html`, arriba de todo, completá el bloque de configuración:

```js
const SONORACK = {
  github: "javiercaliz/SonoRack",   // usuario/repositorio de GitHub
  cafecito: "javicaliz",           // tu usuario de cafecito.app (vacío: sin botones)
  exe: "SonoRack.exe",             // nombre del archivo que subís en cada versión
  version: "0.1.0",
  size: "8.7 MB",
};
```

Todos los botones de descarga, GitHub y Cafecito se arman solos con esos datos.

## Idiomas

La página está en español (escrito en `index.html`) e inglés (`i18n.js`). Cada texto traducible lleva
`data-i18n="clave"` y su versión en inglés va en `i18n.js` con la misma clave. El idioma se elige por el
del navegador, se cambia con las banderas (y se recuerda) o se fuerza con `?lang=en` / `?lang=es`.

## Cómo funciona la descarga directa

El botón apunta a `https://github.com/javiercaliz/SonoRack/releases/latest/download/SonoRack.exe`,
que GitHub redirige siempre al archivo de la **última versión**. Para publicar una nueva, subí una etiqueta:

```powershell
git tag v0.1.1
git push origin v0.1.1
```

El workflow `release.yml` compila y adjunta `SonoRack.exe`. Acordate de actualizar `version` acá arriba.

## Publicación

`.github/workflows/pages.yml` sube esta carpeta a GitHub Pages en cada cambio en `main`:
https://javiercaliz.github.io/SonoRack/ (requiere *Settings → Pages → Source: GitHub Actions*).
## Imágenes

`img/` tiene capturas reales del programa (`app`, `tuner`, `practice`, `effects` en WebP), el logo y los íconos.
Los originales en alta del ícono y el logo están en `../assets/`.
