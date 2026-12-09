let canvas, context;
function surface() {
  if (!context) {
    canvas = typeof OffscreenCanvas !== 'undefined' ? new OffscreenCanvas(1, 1) : document.createElement('canvas');
    context = canvas.getContext('2d', { willReadFrequently: true });
  }
  return context;
}
export function text_width(font, text) {
  const g = surface();
  g.font = font;
  return g.measureText(text).width;
}
export function font_ascent(font) {
  const g = surface();
  g.font = font;
  return g.measureText('Hg').fontBoundingBoxAscent;
}
export function font_descent(font) {
  const g = surface();
  g.font = font;
  return g.measureText('Hg').fontBoundingBoxDescent;
}
// u16 width, u16 height, i16 left, i16 top with positive down from the baseline, then width * height coverage bytes
export function text_raster(font, text) {
  const g = surface();
  g.font = font;
  const m = g.measureText(text);
  const left = Math.floor(-m.actualBoundingBoxLeft) - 1;
  const right = Math.ceil(m.actualBoundingBoxRight) + 1;
  const ascent = Math.ceil(m.actualBoundingBoxAscent) + 1;
  const descent = Math.ceil(m.actualBoundingBoxDescent) + 1;
  const width = right - left;
  const height = ascent + descent;
  if (width <= 0 || height <= 0 || width > 65535 || height > 65535) return new Uint8Array(8);
  canvas.width = width;
  canvas.height = height;
  g.font = font;
  g.fillStyle = '#fff';
  g.textBaseline = 'alphabetic';
  g.clearRect(0, 0, width, height);
  g.fillText(text, -left, ascent);
  const pixels = g.getImageData(0, 0, width, height).data;
  const out = new Uint8Array(8 + width * height);
  const view = new DataView(out.buffer);
  view.setUint16(0, width, true);
  view.setUint16(2, height, true);
  view.setInt16(4, left, true);
  view.setInt16(6, -ascent, true);
  for (let i = 0, n = width * height; i < n; i++) out[8 + i] = pixels[4 * i + 3];
  return out;
}
