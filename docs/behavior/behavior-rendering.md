# Appearance

Stilra shares theme colors and controls across its desktop apps. Change appearance in the [shared config](behavior-config.md).

## Animations

Window opening, closing, layout changes and workspace transitions use short animations. The `animations` block controls their speed and duration; `animations = off` disables them. Reduced-motion settings are respected.

## Translucency, blur, frost

Window opacity, blur and frost can be set globally or per application. The `theme` block changes desktop colors and surface appearance.

For a wallpaper, set a path and placement mode:

```conf
wallpaper {
    path = ~/Pictures/wallpaper.png
    mode = fill
}
```

A folder can supply a slideshow. Placement modes include fill, fit, center and tile; use `wm --default-config` for the available settings.

## Image decoding

The image viewer, wallpaper and thumbnails share PNG, JPEG and WebP support. Unreadable images fall back to a placeholder or solid background.

## Text shaping

Desktop apps share font rendering and text controls. Fonts can be chosen in the panel settings. Some complex text shaping remains limited; see [known limitations](../architecture/limitations.md).
