// Reads an image file and returns it resized to fit 128 by 128 px as a PNG data URL.
export async function imageToDataUrl(file: File, size = 128): Promise<string> {
  if (!/^image\/(png|jpeg|svg\+xml|webp|gif)$/.test(file.type)) throw new Error("Pick a PNG, JPG, SVG, WebP or GIF image.");
  if (file.size > 8 * 1024 * 1024) throw new Error("That image is larger than 8 MB.");
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    img.decoding = "async";
    img.src = url;
    await img.decode();
    const w = img.naturalWidth || size;
    const h = img.naturalHeight || size;
    // Cover crop to a square, like an avatar.
    const side = Math.min(w, h);
    const canvas = document.createElement("canvas");
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("Could not draw the image.");
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, (w - side) / 2, (h - side) / 2, side, side, 0, 0, size, size);
    return canvas.toDataURL("image/png");
  } finally {
    URL.revokeObjectURL(url);
  }
}
