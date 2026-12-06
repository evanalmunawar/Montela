import { zipSync, unzipSync, strToU8, strFromU8 } from 'fflate'
import type { ProjectData } from './timelineTypes'
import { listImageSourcesForExport, registerImageSourceFromBytes } from './imageSources'
import { listVideoSourcesForExport, registerVideoSourceFromBytes } from './videoSources'
import { registerAudioFromVideoFile } from './videoSources'
import { listAudioSourcesForExport, registerAudioSourceFromBytes } from './audioSources'

/**
 * Export/import project sebagai file `.montela` di web -- padanan
 * `project_file.rs` di sisi native (yang pakai `std::fs` + path relatif ke
 * file media di disk), TAPI formatnya beda: di web, media TIDAK berupa path
 * file melainkan bytes yang sudah ter-upload ke memori (lihat
 * `imageSources.ts`/`videoSources.ts`/`audioSources.ts`), jadi file
 * `.montela` web adalah sebuah ARSIP ZIP (dibuat dengan `fflate`, library
 * JS murni tanpa dependency native/WASM tambahan) berisi:
 * - `project.json` -- isi `ProjectData` apa adanya
 * - `manifest.json` -- daftar source media: source_id -> { kind, extension }
 * - `assets/<source_id>.<extension>` -- bytes asli tiap file media
 *
 * Kenapa bukan hanya `project.json` polos: project yang hanya berisi
 * `source_id` tidak ada gunanya kalau dibuka di komputer/sesi browser lain
 * (source_id cuma string, medianya hilang) -- membundel medianya langsung
 * adalah satu-satunya cara file `.montela` web benar-benar portable, sama
 * seperti tujuan path-relatif-ke-media di versi native.
 *
 * Audio yang di-extract dari file video (lihat `videoSources.ts`,
 * source_id berpola `<video_source_id>-audio`) SENGAJA TIDAK dibundel
 * sebagai asset audio terpisah -- itu akan jadi duplikat bytes yang sama
 * dengan video-nya. Sebagai gantinya, saat import, begitu video-nya
 * ter-register ulang, audio-nya di-extract ULANG dari situ (persis seperti
 * alur awal di `VideoImport.tsx`).
 */

const CURRENT_FORMAT_VERSION = 1

interface ManifestEntry {
  sourceId: string
  kind: 'image' | 'video' | 'audio'
  extension: string
}

interface Manifest {
  formatVersion: number
  project: ProjectData
  assets: ManifestEntry[]
}

/** Source audio dengan id berpola `<videoSourceId>-audio` dianggap hasil extract dari video, bukan asset audio sendiri. */
function isAudioExtractedFromVideo(audioSourceId: string, videoSourceIds: Set<string>): boolean {
  if (!audioSourceId.endsWith('-audio')) return false
  const videoSourceId = audioSourceId.slice(0, -'-audio'.length)
  return videoSourceIds.has(videoSourceId)
}

/**
 * Bundel `project` beserta semua source media yang sedang terdaftar jadi
 * satu file ZIP (`.montela`), dikembalikan sebagai `Blob` siap diunduh
 * (lihat `ProjectFileControls.tsx`).
 */
export function exportProjectFile(project: ProjectData): Blob {
  const images = listImageSourcesForExport()
  const videos = listVideoSourcesForExport()
  const audios = listAudioSourcesForExport()
  const videoSourceIds = new Set(videos.map((v) => v.sourceId))

  const manifest: Manifest = {
    formatVersion: CURRENT_FORMAT_VERSION,
    project,
    assets: [
      ...images.map((s) => ({ sourceId: s.sourceId, kind: 'image' as const, extension: s.extension })),
      ...videos.map((s) => ({ sourceId: s.sourceId, kind: 'video' as const, extension: s.extension })),
      ...audios
        .filter((s) => !isAudioExtractedFromVideo(s.sourceId, videoSourceIds))
        .map((s) => ({ sourceId: s.sourceId, kind: 'audio' as const, extension: s.extension })),
    ],
  }

  const files: Record<string, Uint8Array> = {
    'manifest.json': strToU8(JSON.stringify(manifest)),
  }
  for (const source of images) {
    files[`assets/${source.sourceId}.${source.extension}`] = source.bytes
  }
  for (const source of videos) {
    files[`assets/${source.sourceId}.${source.extension}`] = source.bytes
  }
  for (const source of audios) {
    if (isAudioExtractedFromVideo(source.sourceId, videoSourceIds)) continue
    files[`assets/${source.sourceId}.${source.extension}`] = source.bytes
  }

  const zipped = zipSync(files, { level: 6 })
  return new Blob([new Uint8Array(zipped)], { type: 'application/zip' })
}

/**
 * Buka file `.montela` (ZIP) yang dipilih user: daftarkan ulang semua
 * source media ke registry masing-masing (`imageSources.ts`/
 * `videoSources.ts`/`audioSources.ts`), lalu kembalikan `ProjectData` siap
 * dipakai sebagai project aktif (lihat `Dashboard.tsx`).
 *
 * Melempar `Error` dengan pesan berbahasa Indonesia yang bisa ditampilkan
 * langsung ke user kalau file bukan `.montela` yang valid.
 */
export async function importProjectFile(file: File): Promise<ProjectData> {
  const arrayBuffer = await file.arrayBuffer()
  let entries: Record<string, Uint8Array>
  try {
    entries = unzipSync(new Uint8Array(arrayBuffer))
  } catch {
    throw new Error(`File "${file.name}" bukan file .montela yang valid (gagal dibuka sebagai arsip)`)
  }

  const manifestBytes = entries['manifest.json']
  if (!manifestBytes) {
    throw new Error(`File "${file.name}" bukan file .montela yang valid (manifest.json tidak ditemukan)`)
  }

  let manifest: Manifest
  try {
    manifest = JSON.parse(strFromU8(manifestBytes)) as Manifest
  } catch {
    throw new Error(`File "${file.name}" bukan file .montela yang valid (manifest.json rusak)`)
  }

  // Daftarkan ulang video DULU, supaya audio hasil extract dari video
  // (source_id berpola `<video_source_id>-audio`, lihat
  // `isAudioExtractedFromVideo` di atas -- TIDAK ikut dibundel sebagai asset
  // audio tersendiri) bisa langsung di-extract ulang begitu video-nya siap,
  // dari `File` yang sama persis dengan yang dipakai untuk register video.
  const videoAssets = manifest.assets.filter((a) => a.kind === 'video')
  const imageAssets = manifest.assets.filter((a) => a.kind === 'image')
  const audioAssets = manifest.assets.filter((a) => a.kind === 'audio')

  for (const asset of imageAssets) {
    const bytes = entries[`assets/${asset.sourceId}.${asset.extension}`]
    if (!bytes) continue
    registerImageSourceFromBytes(asset.sourceId, asset.extension, bytes)
  }

  for (const asset of videoAssets) {
    const bytes = entries[`assets/${asset.sourceId}.${asset.extension}`]
    if (!bytes) continue
    const { file: videoFile } = await registerVideoSourceFromBytes(asset.sourceId, asset.extension, bytes)
    const audioSourceId = `${asset.sourceId}-audio`
    const projectUsesThisAudioClip = manifest.project.tracks.some((t) =>
      t.clips.some((c) => c.source_id === audioSourceId),
    )
    if (projectUsesThisAudioClip) {
      await registerAudioFromVideoFile(audioSourceId, videoFile)
    }
  }

  for (const asset of audioAssets) {
    const bytes = entries[`assets/${asset.sourceId}.${asset.extension}`]
    if (!bytes) continue
    await registerAudioSourceFromBytes(asset.sourceId, asset.extension, bytes)
  }

  return manifest.project
}
