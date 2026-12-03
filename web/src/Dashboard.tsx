import { useState } from 'react'
import './App.css'
import EnginePreview from './EnginePreview'
import Timeline from './Timeline'
import ExportButton from './ExportButton'
import AudioImport from './AudioImport'
import PlaybackTransport from './PlaybackTransport'
import type { ProjectData } from './timelineTypes'

/**
 * Halaman app editor (dulu isi App.tsx sebelum ada routing landing/dashboard
 * -- lihat App.tsx & Landing.tsx). Dipasang di path /dashboard.
 */

/**
 * Project demo awal untuk UI timeline MVP: dua track video, keduanya
 * berisi clip yang memakai source demo yang sama ('demo-red', didaftarkan
 * di EnginePreview) -- cukup untuk membuktikan drag-drop (dalam track &
 * antar track) dan render ulang bekerja, sebelum ada UI import media
 * sungguhan.
 */
function createDemoProject(): ProjectData {
  return {
    name: 'Demo Project',
    tracks: [
      {
        id: 'v1',
        kind: 'Video',
        name: 'Video 1',
        clips: [
          { id: 'c1', source_id: 'demo-red', start_at: 0, duration: 1_000_000, source_in: 0 },
          { id: 'c2', source_id: 'demo-red', start_at: 1_500_000, duration: 1_000_000, source_in: 0 },
        ],
      },
      {
        id: 'v2',
        kind: 'Video',
        name: 'Video 2',
        clips: [{ id: 'c3', source_id: 'demo-red', start_at: 500_000, duration: 800_000, source_in: 0 }],
      },
    ],
  }
}

function Dashboard() {
  const [project, setProject] = useState<ProjectData>(createDemoProject)
  const [positionUs, setPositionUs] = useState(0)

  return (
    <main className="placeholder">
      <h1>Montela</h1>
      <p>Video editor profesional, gratis, dibangun dari nol.</p>
      <p className="status">🚧 Dalam pengembangan awal</p>
      <EnginePreview project={project} positionUs={positionUs} />
      <PlaybackTransport project={project} positionUs={positionUs} onPositionChange={setPositionUs} />
      <Timeline project={project} onChange={setProject} />
      <AudioImport project={project} onChange={setProject} />
      <ExportButton project={project} />
    </main>
  )
}

export default Dashboard
