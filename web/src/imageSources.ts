/**
 * Registry in-memory untuk source GAMBAR (image/vector) yang sudah diupload
 * user, dipakai oleh clip di track Video (lihat `ImageImport.tsx`).
 *
 * Berbeda dari `audioSources.ts` (yang menyimpan `AudioBuffer` hasil decode
 * Web Audio API karena engine Rust tidak punya decoder audio sama sekali),
 * di sini yang disimpan adalah BYTES MENTAH file asli -- decoder gambar
 * (PNG/JPEG/WebP/GIF/BMP/SVG) sudah ada di engine Rust/WASM (lihat
 * `media/image.rs`, `media/vector.rs`), jadi tidak perlu decode di sisi JS
 * sama sekali. Bytes ini didaftarkan ke instance `Engine` lewat
 * `engine.registerSource(sourceId, extension, bytes)`.
 *
 * Kenapa bytes disimpan di registry JS terpisah, bukan cukup register sekali
 * ke satu instance Engine: ada LEBIH DARI SATU instance `Engine` WASM yang
 * hidup bersamaan (`EnginePreview.tsx` untuk preview real-time, dan
 * `ExportButton.tsx` yang membuat instance baru sendiri tiap kali export) --
 * keduanya perlu register ulang source yang sama saat masing-masing di-setup.
 * Registry ini jadi satu sumber kebenaran "file apa saja yang sudah
 * diupload", sama pola seperti `engineDemoSource.ts::createRedPng1x1`
 * (source demo) tapi untuk file sungguhan.
 */

export type ImageSourceKind = 'image' | 'vector'

interface RegisteredImageSource {
  bytes: Uint8Array
  /** Ekstensi tanpa titik, dipakai engine untuk memilih decoder (lihat `SourceRegistry` Rust). */
  extension: string
  kind: ImageSourceKind
}

const imageSources = new Map<string, RegisteredImageSource>()

/** Ekstensi yang didukung decoder image Rust (`media/image.rs`, via crate `image`). */
const IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'])
/** Ekstensi yang didukung decoder vector Rust (`media/vector.rs`, via `resvg`). */
const VECTOR_EXTENSIONS = new Set(['svg'])

export function extensionFromFileName(fileName: string): string {
  const dotIndex = fileName.lastIndexOf('.')
  return dotIndex === -1 ? '' : fileName.slice(dotIndex + 1).toLowerCase()
}

export function isSupportedImageExtension(extension: string): boolean {
  return IMAGE_EXTENSIONS.has(extension) || VECTOR_EXTENSIONS.has(extension)
}

/**
 * Baca `file` jadi bytes dan simpan di registry dengan key `sourceId`.
 * TIDAK melakukan decode apapun di sisi JS -- hanya membaca bytes mentah,
 * decode sesungguhnya terjadi di Rust/WASM saat `registerSource` dipanggil
 * pada instance `Engine` (lihat `EnginePreview.tsx`/`ExportButton.tsx`).
 */
export async function registerImageSource(sourceId: string, file: File): Promise<void> {
  const extension = extensionFromFileName(file.name)
  if (!isSupportedImageExtension(extension)) {
    throw new Error(`Format file "${extension || file.name}" belum didukung (coba PNG/JPG/WebP/GIF/BMP/SVG)`)
  }
  const arrayBuffer = await file.arrayBuffer()
  imageSources.set(sourceId, {
    bytes: new Uint8Array(arrayBuffer),
    extension,
    kind: VECTOR_EXTENSIONS.has(extension) ? 'vector' : 'image',
  })
}

/**
 * Daftarkan SEMUA source gambar yang sudah di-upload ke satu instance
 * `Engine` WASM. Dipanggil oleh `EnginePreview.tsx` saat setup dan
 * `ExportButton.tsx` tiap kali export dimulai (instance Engine baru tiap
 * kali) -- idempotent, aman dipanggil berkali-kali untuk instance Engine
 * yang sama maupun berbeda.
 */
export async function registerAllImageSourcesTo(engine: {
  registerSource: (sourceId: string, extension: string, bytes: Uint8Array) => Promise<void>
}): Promise<void> {
  for (const [sourceId, source] of imageSources) {
    await engine.registerSource(sourceId, source.extension, source.bytes)
  }
}

export function hasImageSource(sourceId: string): boolean {
  return imageSources.has(sourceId)
}

/**
 * Semua source gambar/vector yang sudah terdaftar beserta bytes & ekstensi
 * aslinya -- dipakai `projectFile.ts` untuk membundel file .montela (ZIP
 * berisi project.json + assets/) supaya project bisa dibuka lagi di
 * komputer lain tanpa kehilangan media gambarnya.
 */
export function listImageSourcesForExport(): Array<{ sourceId: string; extension: string; bytes: Uint8Array }> {
  return Array.from(imageSources, ([sourceId, source]) => ({
    sourceId,
    extension: source.extension,
    bytes: source.bytes,
  }))
}

/** Daftarkan source gambar dari bytes yang sudah ada (dipakai saat import file .montela, bukan dari upload `File` baru). */
export function registerImageSourceFromBytes(sourceId: string, extension: string, bytes: Uint8Array): void {
  if (!isSupportedImageExtension(extension)) return
  imageSources.set(sourceId, {
    bytes,
    extension,
    kind: VECTOR_EXTENSIONS.has(extension) ? 'vector' : 'image',
  })
}
