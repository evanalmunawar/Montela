import { useEffect, useState } from 'react'
import './App.css'
import EnginePreview from './EnginePreview'
import Timeline from './Timeline'
import ExportButton from './ExportButton'
import AudioImport from './AudioImport'
import ImageImport from './ImageImport'
import VideoImport from './VideoImport'
import TextEditor from './TextEditor'
import ClipPropertiesPanel from './ClipPropertiesPanel'
import PlaybackTransport from './PlaybackTransport'
import { useProjectHistory, loadAutosavedProject } from './useProjectHistory'
import ProjectFileControls from './ProjectFileControls'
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
  // Project awal: pakai autosave dari localStorage kalau ada, kalau tidak
  // fallback ke demo project (lihat useProjectHistory.ts untuk undo/redo +
  // autosave). Lazy initializer (fungsi) supaya localStorage cuma dibaca
  // sekali saat mount, bukan di tiap render.
  const [initialProject] = useState<ProjectData>(() => loadAutosavedProject() ?? createDemoProject())
  const { project, update: setProject, undo, redo, canUndo, canRedo } = useProjectHistory(initialProject)
  const [positionUs, setPositionUs] = useState(0)

  // Keyboard shortcut Ctrl+Z / Cmd+Z (undo) dan Ctrl+Shift+Z / Cmd+Shift+Z
  // (redo) -- dipasang di window, bukan per-elemen, supaya jalan dari mana
  // saja fokus pengguna berada di halaman editor.
  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      const isUndoRedoKey = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z'
      if (!isUndoRedoKey) return
      event.preventDefault()
      if (event.shiftKey) {
        redo()
      } else {
        undo()
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [undo, redo])
  // Clip teks yang sedang dipilih untuk diedit (lihat Timeline.tsx::onSelectClip
  // & TextEditor.tsx). `null` berarti TextEditor dalam mode "tambah baru".
  const [selectedTextClip, setSelectedTextClip] = useState<{ trackId: string; clipId: string } | null>(null)
  // Clip video/audio yang sedang dipilih untuk dibuka ClipPropertiesPanel
  // (transisi & efek) -- lihat `onSelectClip` di bawah untuk pembagian
  // dengan `selectedTextClip`.
  const [selectedMediaClip, setSelectedMediaClip] = useState<{ trackId: string; clipId: string } | null>(null)

  return (
    <main className="placeholder">
      <h1>Montela</h1>
      <p>Video editor profesional, gratis, dibangun dari nol.</p>
      <p className="status">🚧 Dalam pengembangan awal</p>
      <EnginePreview project={project} positionUs={positionUs} />
      <div className="history-controls">
        <button type="button" onClick={undo} disabled={!canUndo} title="Undo (Ctrl+Z)">
          ↶ Undo
        </button>
        <button type="button" onClick={redo} disabled={!canRedo} title="Redo (Ctrl+Shift+Z)">
          ↷ Redo
        </button>
      </div>
      <ProjectFileControls project={project} onOpenProject={setProject} />
      <PlaybackTransport project={project} positionUs={positionUs} onPositionChange={setPositionUs} />
      <Timeline
        project={project}
        onChange={setProject}
        onSelectClip={(selection) => {
          const track = project.tracks.find((t) => t.id === selection.trackId)
          // Clip teks membuka TextEditor; clip video/audio membuka
          // ClipPropertiesPanel (transisi & efek). Keduanya saling eksklusif.
          if (track?.kind === 'Text') {
            setSelectedTextClip(selection)
            setSelectedMediaClip(null)
          } else if (track?.kind === 'Video' || track?.kind === 'Audio') {
            setSelectedMediaClip(selection)
            setSelectedTextClip(null)
          }
        }}
      />
      <ImageImport project={project} onChange={setProject} />
      <VideoImport project={project} onChange={setProject} />
      <AudioImport project={project} onChange={setProject} />
      <TextEditor
        key={selectedTextClip?.clipId ?? 'new'}
        project={project}
        selectedClip={selectedTextClip}
        onChange={setProject}
        onDoneEditing={() => setSelectedTextClip(null)}
      />
      {selectedMediaClip && (
        <ClipPropertiesPanel
          key={selectedMediaClip.clipId}
          project={project}
          selectedClip={selectedMediaClip}
          positionUs={positionUs}
          onChange={setProject}
          onClose={() => setSelectedMediaClip(null)}
        />
      )}
      <ExportButton project={project} />
    </main>
  )
}

export default Dashboard
