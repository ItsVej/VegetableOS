# Vej Open Pod mark

`vej-pod.svg` comes from the Vej brand kit at revision `6e9e3c3`
(`assets/brand/mark-small.svg`). Vej licenses its vectors under Apache-2.0.
VegetableOS uses the mark with the owner's permission. Apache-2.0 grants no
trademark rights.

Geometry, title and viewBox are unchanged; the fill is the brand’s dark-background
pod colour, `#7CBE8E` (original: `#245C3A`).

The Containerfile pins the Fedora builder digest; `chafa`, `librsvg2-tools` and
`ImageMagick` follow Fedora's repositories, which retain only the latest updates.
[render.sh](render.sh) rasterises at
800×832, reduces to 20×20 monochrome pixels with a fixed threshold, and renders
20×10 half-block cells without dithering. The pod and each of its three peas
remain separate shapes. Every foreground pixel uses **24-bit colour** `#7CBE8E`;
there are no background colours, gradients or antialiasing shades in the output.

[vej-pod-preview.txt](vej-pod-preview.txt) is the exact glyph preview without ANSI
escapes. [vej-pod.sha256](vej-pod.sha256) records the expected ANSI file SHA-256;
the image build checks both the preview and hash and fails on a rendering change.
To accept a rendering change from tool updates or geometry, render with `render.sh` in the builder, inspect the
three separate circles, and review the preview and checksum diff together.
Only `/vej-pod.txt` enters the host; the SVG and render tools stay in the builder.
