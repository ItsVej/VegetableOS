# Vej Open Pod mark

`vej-pod.svg` is the founder’s small-size Open Pod mark from
[LodeKennes/Vej](https://github.com/LodeKennes/Vej), commit `6e9e3c3`,
[`assets/brand/mark-small.svg`](https://github.com/LodeKennes/Vej/blob/6e9e3c3/assets/brand/mark-small.svg),
supplied by the founder for this task. The upstream
[brand README](https://github.com/LodeKennes/Vej/blob/6e9e3c3/assets/brand/README.md)
states “Vej-authored vectors, layouts and copy follow the repository Apache-2.0 license”; see
[Vej’s LICENSE](https://github.com/LodeKennes/Vej/blob/6e9e3c3/LICENSE).
Apache-2.0 grants no trademark rights; this mark is used with the owner’s permission
(the same owner as VegetableOS).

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
