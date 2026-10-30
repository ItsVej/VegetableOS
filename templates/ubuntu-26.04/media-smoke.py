#!/usr/bin/env python3
"""Real document/media operations as the workspace user, without network inputs."""
import pathlib
import subprocess
import tempfile

from PIL import Image, ImageDraw, ImageFont


def run(*args):
    result = subprocess.run(args, check=True, capture_output=True, text=True, timeout=120)
    return result.stdout


with tempfile.TemporaryDirectory(prefix='media-smoke-') as directory:
    work = pathlib.Path(directory)
    image = Image.new('RGB', (2400, 1000), 'white')
    draw = ImageDraw.Draw(image)
    font = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 96)
    draw.text((160, 350), 'VegetableOS offline OCR sample', font=font, fill='black')
    image.save(work / 'input.png', dpi=(300, 300))
    # Pillow writes a raster-only PDF, proving OCR rather than existing PDF text.
    image.save(work / 'input.pdf', resolution=300)
    assert not run('pdftotext', str(work / 'input.pdf'), '-').strip()
    run('ocrmypdf', '--language', 'eng', '--output-type', 'pdf', '--optimize', '0',
        str(work / 'input.pdf'), str(work / 'searchable.pdf'))
    assert 'VegetableOS offline OCR sample' in run('pdftotext', str(work / 'searchable.pdf'), '-')
    print('TEMPLATE-OCR PASS: generated raster-only PDF -> OCRmyPDF -> pdftotext expected text', flush=True)
    (work / 'input.md').write_text('# VegetableOS document\n\nOffline document conversion.\n')
    run('pandoc', str(work / 'input.md'), '--standalone', '-o', str(work / 'document.html'))
    assert '<h1' in (work / 'document.html').read_text() and 'Offline document conversion.' in (work / 'document.html').read_text()
    print('TEMPLATE-PANDOC PASS: Markdown -> standalone HTML', flush=True)
    run('vips', 'thumbnail', str(work / 'input.png'), str(work / 'thumbnail.png'), '240')
    with Image.open(work / 'thumbnail.png') as thumbnail:
        assert thumbnail.size == (240, 100), thumbnail.size
    print('TEMPLATE-VIPS PASS: PNG -> 240x100 thumbnail', flush=True)
    run('ffmpeg', '-nostdin', '-v', 'error', '-f', 'lavfi', '-i',
        'testsrc=size=160x120:rate=10', '-t', '1', '-c:v', 'mpeg4', '-pix_fmt', 'yuv420p', str(work / 'clip.mp4'))
    duration = float(run('ffprobe', '-v', 'error', '-show_entries', 'format=duration',
                         '-of', 'default=noprint_wrappers=1:nokey=1', str(work / 'clip.mp4')))
    assert 0.9 <= duration <= 1.1, duration
    print(f'TEMPLATE-FFMPEG PASS: lavfi -> clip.mp4; ffprobe duration={duration}', flush=True)
    run('pandoc', str(work / 'input.md'), '-o', str(work / 'office.odt'))
    run('libreoffice', '-env:UserInstallation=' + (work / 'lo-profile').as_uri(),
        '--headless', '--convert-to', 'pdf', '--outdir', directory, str(work / 'office.odt'))
    assert 'Offline document conversion.' in run('pdftotext', str(work / 'office.pdf'), '-')
    print('TEMPLATE-LIBREOFFICE PASS: generated ODT -> headless PDF -> expected text', flush=True)
