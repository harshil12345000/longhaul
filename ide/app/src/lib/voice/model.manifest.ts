// The voice model: which files, from where, how big and their SHA-256. Pinned to one commit of the official
// Hugging Face repo, so the bytes can never change under us. Erasable TypeScript only.

export interface ModelFile {
  path: string;
  bytes: number;
  sha256: string;
}

export const MODEL = {
  id: "moonshine-tiny-int8",
  name: "Moonshine tiny (English)",
  licence: "MIT",
  repo: "onnx-community/moonshine-tiny-ONNX",
  revision: "a6da1241cd305dcd64eab1edbd615f2bb9aabb95",
  languages: ["en"] as string[],
  files: [
    { path: "onnx/encoder_model_quantized.onnx", bytes: 7937661, sha256: "c6fc4b7bc5af75c0591fd157a1f3829b533d18e9769a888fd95a62e470dd4f4a" },
    { path: "onnx/decoder_model_merged_quantized.onnx", bytes: 20243286, sha256: "eed87831c3a6103534aae7d47a5d485025c659a1323901513961c39fe8a1a367" },
    { path: "tokenizer.json", bytes: 3761754, sha256: "7b913404bdd039af4756783218af4440bc07fb7d6d8258d677e34f95b3ec416f" },
  ] as ModelFile[],
};

export const MODEL_BYTES = MODEL.files.reduce((n, f) => n + f.bytes, 0);

/** The download address of one file, at the pinned commit. */
export function fileUrl(f: ModelFile, base = "https://huggingface.co"): string {
  return `${base}/${MODEL.repo}/resolve/${MODEL.revision}/${f.path}`;
}

/** The name a file is stored under (flat, inside the model's own folder). */
export function storedName(f: ModelFile): string {
  return f.path.replace(/\//g, "_");
}
