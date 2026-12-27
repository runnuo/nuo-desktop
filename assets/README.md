# Nuo Desktop artwork

<img src="icons/aurora.svg" width="96" height="96" alt="Aurora landscape"> <img src="icons/brand.svg" width="48" height="48" alt="Folded N">

[The landscape](icons/aurora.svg), [folded N](icons/brand.svg) and controls are original Nuo vectors. Open any SVG directly to inspect its geometry. The same vectors ship in both run modes. The [Standalone display](icons/standalone.svg) echoes the mountain scene, while the [Client servers](icons/client.svg) identify either transport.

<img src="icons/standalone.svg" width="48" height="48" alt="Standalone"> <img src="icons/client.svg" width="48" height="48" alt="Client">

## Extension icons

The [Extensions button](icons/extensions.svg) is a workbench control. Each extension maintains its own listing icon in its [Nuo Hub distribution repository](https://github.com/runnuo-hub/hub). To change one, update the recipe's `icon.png` and `metainfo.toml` and submit them for review. The same image appears in the catalog, package review and provider setup. Scenario shortcuts use their agent's icon.

Desktop loads [verified artwork](../docs/dev/guides/catalog.md#listing-icons) at runtime. The built-in library supplies generic category symbols while images are unavailable. Keep extension artwork and per-package mappings out of the workbench assets.

## Control library

| Navigation | Conversation | Workspace | Actions |
| --- | --- | --- | --- |
| ![](icons/sidebar.svg) sidebar | ![](icons/compose.svg) compose | ![](icons/folder.svg) folder | ![](icons/plus.svg) plus |
| ![](icons/panel.svg) panel | ![](icons/chat.svg) chat | ![](icons/file.svg) file | ![](icons/copy.svg) copy |
| ![](icons/grid.svg) grid | ![](icons/attach.svg) attach | ![](icons/book.svg) book | ![](icons/export.svg) export |
| ![](icons/search.svg) search | ![](icons/send.svg) send | ![](icons/code.svg) code | ![](icons/refresh.svg) refresh |
| ![](icons/history.svg) history | ![](icons/stop.svg) stop | ![](icons/branch.svg) branch | ![](icons/check.svg) check |
| ![](icons/chevron_left.svg) chevron_left | ![](icons/model.svg) model | ![](icons/layers.svg) layers | ![](icons/pin.svg) pin |
| ![](icons/right.svg) right | ![](icons/sparkles.svg) sparkles | ![](icons/globe.svg) globe | ![](icons/star.svg) star |
| ![](icons/up.svg) up | ![](icons/command.svg) command | ![](icons/terminal.svg) terminal | ![](icons/trash.svg) trash |
| ![](icons/down.svg) down | ![](icons/keyboard.svg) keyboard | ![](icons/plug.svg) plug | ![](icons/settings.svg) settings |
| ![](icons/arrow_right.svg) arrow_right | ![](icons/tasks.svg) tasks | ![](icons/shield.svg) shield | ![](icons/theme.svg) theme |
| ![](icons/close.svg) close | ![](icons/dot.svg) dot | ![](icons/bolt.svg) bolt | ![](icons/more.svg) more |

## Editing workbench artwork

1. Duplicate [plus.svg](icons/plus.svg) in `assets/icons/`. Use lowercase letters and underscores in a Rust field name such as `arrow_right.svg`. Add the file stem to `WORKBENCH_ICONS` in [build.rs](../build.rs) to generate the corresponding field, such as `state.icons.arrow_right`.
2. Keep the SVG header and footer unchanged. Draw on a 24 × 24 grid with a two-unit optical margin. Controls use two-unit strokes, round caps and round joins. Give small solid marks a fill.
3. Put each path on a separate line in paint order. Start with `M`. Write an explicit uppercase `M`, `L`, `Q`, `C` or `Z` for every command. Separate commands and coordinates with spaces. Convert transforms, shapes and arcs to absolute paths before adding them.
4. Use `currentColor` for controls so hover, disabled and theme colours come from Optics. Illustrations may mix foreground paths with fixed opaque `#RRGGBB` colours. Keep each asset within the native limit of 64 paths.
5. Add a preview above and run `cargo test --locked ui::icons` from the desktop checkout. Check the result at its actual size in both light and dark themes.

```svg
<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <path stroke="currentColor" d="M 4 12 L 20 12 M 12 4 L 12 20"/>
</svg>
```

[build.rs](../build.rs) compiles only explicitly registered workbench SVGs into Optics path builders in Cargo's output directory. The [compiler](svg.rs) accepts only the template above with `stroke` or `fill`. Unsupported markup fails the build with the asset path. [IconSet](../src/ui/icons.rs) registers each vector once per workbench. The built application needs no asset directory, network access or SVG parser.
