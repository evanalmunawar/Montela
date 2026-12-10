import { useEffect, useRef } from 'react'
import { getAudioSource } from './audioSources'
import type { TimeUs } from './timelineTypes'

/**
 * Render visual waveform satu clip audio, memakai `AudioBuffer` yang sudah
 * di-decode penuh di `audioSources.ts` (TIDAK perlu decode ulang -- cuma
 * baca sample yang sudah ada). Digambar lewat `<canvas>` murni (bukan SVG),
 * karena jumlah sample per clip bisa sangat banyak (ribuan-jutaan), dan
 * canvas jauh lebih murah untuk area solid seperti ini daripada elemen DOM
 * per-sample atau path SVG raksasa.
 *
 * Hanya menggambar rentang `[source_in, source_in + duration)` dari buffer
 * -- bagian buffer yang benar-benar dipakai clip ini di timeline (trim-in/
 * trim-out tidak digambar), konsisten dengan bagaimana `audioMixdown.ts`/
 * `audioPlaybackScheduler.ts` membaca source yang sama.
 *
 * Murni dekoratif/visual: tidak pernah memengaruhi data project atau audio
 * mixdown sama sekali, cuma preview di `Timeline.tsx`.
 */
export interface AudioWaveformProps {
  sourceId: string
  sourceIn: TimeUs
  duration: TimeUs
  widthPx: number
  heightPx: number
}

function AudioWaveform({ sourceId, sourceIn, duration, widthPx, heightPx }: AudioWaveformProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return

    const buffer = getAudioSource(sourceId)
    // Device pixel ratio supaya waveform tetap tajam di layar HiDPI --
    // canvas digambar di resolusi fisik lalu di-scale-down via CSS.
    const dpr = window.devicePixelRatio || 1
    const widthCss = Math.max(1, Math.round(widthPx))
    const heightCss = Math.max(1, Math.round(heightPx))
    canvas.width = widthCss * dpr
    canvas.height = heightCss * dpr

    const ctx = canvas.getContext('2d')
    if (!ctx) return
    ctx.clearRect(0, 0, canvas.width, canvas.height)

    if (!buffer) return // source belum/gagal di-decode -- biarkan kosong, tidak error.

    ctx.scale(dpr, dpr)

    const sampleRate = buffer.sampleRate
    const startSample = Math.max(0, Math.floor((sourceIn / 1_000_000) * sampleRate))
    const sampleCount = Math.max(1, Math.floor((duration / 1_000_000) * sampleRate))
    const endSample = Math.min(buffer.length, startSample + sampleCount)

    // Campur semua channel jadi satu representasi mono (rata-rata per
    // sample) -- cukup untuk preview visual, tidak perlu menggambar tiap
    // channel terpisah.
    const channelData: Float32Array[] = []
    for (let c = 0; c < buffer.numberOfChannels; c++) {
      channelData.push(buffer.getChannelData(c))
    }

    const columns = widthCss
    const samplesPerColumn = Math.max(1, Math.floor((endSample - startSample) / columns))
    const midY = heightCss / 2

    ctx.fillStyle = 'rgba(255, 255, 255, 0.55)'
    ctx.beginPath()

    for (let col = 0; col < columns; col++) {
      const rangeStart = startSample + col * samplesPerColumn
      const rangeEnd = Math.min(endSample, rangeStart + samplesPerColumn)
      let min = 0
      let max = 0
      for (let i = rangeStart; i < rangeEnd; i++) {
        for (const data of channelData) {
          const v = data[i] ?? 0
          if (v < min) min = v
          if (v > max) max = v
        }
      }
      const yTop = midY - max * midY
      const yBottom = midY - min * midY
      ctx.rect(col, yTop, 1, Math.max(1, yBottom - yTop))
    }

    ctx.fill()
  }, [sourceId, sourceIn, duration, widthPx, heightPx])

  return (
    <canvas
      className="timeline__clip-waveform"
      ref={canvasRef}
      style={{ width: widthPx, height: heightPx }}
    />
  )
}

export default AudioWaveform
