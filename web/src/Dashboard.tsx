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
import { splitClipAtPosition } from './splitClip'
import { deleteClip, rippleDeleteClip } from './timelineTypes'
import { groupClips, ungroupClips } from './groupClips'
import type { ClipRef } from './groupClips'
import { bulkDeleteClips, bulkRippleDeleteClips } from './bulkSelect'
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
  const [splitStatus, setSplitStatus] = useState<'idle' | 'splitting' | 'error'>('idle')
  const [splitErrorMessage, setSplitErrorMessage] = useState<string | null>(null)

  // Clip mana pun yang sedang dipilih (teks ATAU media) bisa dipotong --
  // split tidak peduli jenis track-nya, lihat `splitClip.ts`.
  const selectedClipForSplit = selectedTextClip ?? selectedMediaClip
  const selectedClipData = selectedClipForSplit
    ? project.tracks
        .find((t) => t.id === selectedClipForSplit.trackId)
        ?.clips.find((c) => c.id === selectedClipForSplit.clipId)
    : null
  // Tombol split hanya aktif kalau playhead BENAR-BENAR di dalam rentang
  // clip (bukan di tepi) -- sama seperti validasi `SplitPointOutsideClip` di
  // Rust, dicek dulu di sini supaya tombol disabled lebih awal daripada
  // menunggu error dari WASM.
  const canSplit =
    selectedClipForSplit !== null &&
    selectedClipData !== null &&
    selectedClipData !== undefined &&
    positionUs > selectedClipData.start_at &&
    positionUs < selectedClipData.start_at + selectedClipData.duration

  async function handleSplit() {
    if (!selectedClipForSplit || !canSplit) return
    setSplitStatus('splitting')
    setSplitErrorMessage(null)
    try {
      const newRightClipId = crypto.randomUUID()
      const updatedProject = await splitClipAtPosition(
        project,
        selectedClipForSplit.trackId,
        selectedClipForSplit.clipId,
        positionUs,
        newRightClipId,
      )
      setProject(updatedProject)
      setSplitStatus('idle')
    } catch (err) {
      console.error(err)
      setSplitErrorMessage(err instanceof Error ? err.message : String(err))
      setSplitStatus('error')
    }
  }

  // Delete biasa ("lift" -- sisakan gap) dan ripple delete (tutup gap,
  // geser clip sesudahnya di track yang sama) sama-sama membersihkan
  // seleksi clip setelahnya, karena clip-nya sudah tidak ada lagi.
  function handleDelete() {
    if (!selectedClipForSplit) return
    setProject(deleteClip(project, selectedClipForSplit.trackId, selectedClipForSplit.clipId))
    setSelectedTextClip(null)
    setSelectedMediaClip(null)
  }

  function handleRippleDelete() {
    if (!selectedClipForSplit) return
    setProject(rippleDeleteClip(project, selectedClipForSplit.trackId, selectedClipForSplit.clipId))
    setSelectedTextClip(null)
    setSelectedMediaClip(null)
  }

  // Seleksi clip untuk operasi Group (lihat groupClips.ts) -- terpisah dari
  // selectedTextClip/selectedMediaClip (yang untuk MEMBUKA panel edit),
  // karena grouping butuh memilih BEBERAPA clip sekaligus, lintas track dan
  // lintas jenis (video/audio/teks boleh campur dalam satu grup).
  const [groupSelectionList, setGroupSelectionList] = useState<ClipRef[]>([])
  const [groupError, setGroupError] = useState<string | null>(null)
  const groupSelectionClipIds = new Set(groupSelectionList.map((r) => r.clipId))

  function handleToggleGroupSelection(selection: ClipRef) {
    setGroupError(null)
    setGroupSelectionList((prev) => {
      const exists = prev.some((r) => r.trackId === selection.trackId && r.clipId === selection.clipId)
      return exists
        ? prev.filter((r) => !(r.trackId === selection.trackId && r.clipId === selection.clipId))
        : [...prev, selection]
    })
  }

  function handleGroup() {
    const groupId = crypto.randomUUID()
    const { project: updatedProject, error } = groupClips(project, groupId, groupSelectionList)
    if (error) {
      setGroupError(error)
      return
    }
    setProject(updatedProject)
    setGroupSelectionList([])
    setGroupError(null)
  }

  // Ungroup berlaku untuk grup yang dimiliki clip yang SEDANG dipilih untuk
  // split/delete (selectedClipForSplit) -- lebih intuitif daripada menambah
  // mode seleksi terpisah lagi: user klik satu clip anggota grup, lalu klik
  // "Ungroup" untuk melepas SELURUH anggota grup itu.
  const selectedClipGroupId = selectedClipData?.group_id ?? null

  function handleUngroup() {
    if (!selectedClipGroupId) return
    setProject(ungroupClips(project, selectedClipGroupId))
  }

  // Seleksi massal ("Mode Pilih Banyak") untuk operasi bulk hapus/ripple
  // delete/geser bersama -- lihat bulkSelect.ts. SEMENTARA (murni state UI),
  // terpisah total dari groupSelectionList (yang khusus menyiapkan operasi
  // Group permanen di atas) supaya kedua alur seleksi tidak saling
  // mengganggu. Mengaktifkan mode ini TIDAK mengubah mode Group -- keduanya
  // independen, meski menyalakan dua-duanya sekaligus akan membingungkan UI,
  // jadi tombol toggle di bawah mematikan satu sama lain untuk kesederhanaan.
  const [bulkSelectionMode, setBulkSelectionMode] = useState(false)
  const [bulkSelectionList, setBulkSelectionList] = useState<ClipRef[]>([])
  const bulkSelectionClipIds = new Set(bulkSelectionList.map((r) => r.clipId))

  function handleToggleBulkSelectionMode() {
    setBulkSelectionMode((prev) => !prev)
    setBulkSelectionList([])
  }

  function handleToggleBulkSelection(selection: ClipRef) {
    setBulkSelectionList((prev) => {
      const exists = prev.some((r) => r.trackId === selection.trackId && r.clipId === selection.clipId)
      return exists
        ? prev.filter((r) => !(r.trackId === selection.trackId && r.clipId === selection.clipId))
        : [...prev, selection]
    })
  }

  function handleBulkDelete() {
    if (bulkSelectionList.length === 0) return
    setProject(bulkDeleteClips(project, bulkSelectionList))
    setBulkSelectionList([])
  }

  function handleBulkRippleDelete() {
    if (bulkSelectionList.length === 0) return
    setProject(bulkRippleDeleteClips(project, bulkSelectionList))
    setBulkSelectionList([])
  }

  // Ada panel kontekstual (TextEditor mode edit, atau ClipPropertiesPanel)
  // yang pantas tampil di sidebar kanan? TextEditor SELALU dirender (juga
  // sebagai form "tambah teks baru" saat tidak ada seleksi), jadi sidebar
  // baru dianggap kosong kalau tidak ada clip media yang dipilih DAN juga
  // tidak ada track Text sama sekali (lihat TextEditor.tsx -- kalau tidak
  // ada track Text, isinya cuma hint sebaris, bukan form).
  const hasTextTrack = project.tracks.some((t) => t.kind === 'Text')
  const sidebarHasContent = selectedMediaClip !== null || hasTextTrack

  return (
    <main className="studio">
      <header className="studio__header">
        <div className="studio__brand">
          Montela
          <span className="studio__brand-badge">🚧 Dalam pengembangan awal</span>
        </div>
        <div className="studio__header-group">
          <button type="button" onClick={undo} disabled={!canUndo} title="Undo (Ctrl+Z)">
            ↶ Undo
          </button>
          <button type="button" onClick={redo} disabled={!canRedo} title="Redo (Ctrl+Shift+Z)">
            ↷ Redo
          </button>
        </div>
        <div className="studio__header-group">
          <ProjectFileControls project={project} onOpenProject={setProject} />
        </div>
        <div className="studio__header-group studio__header-group--end">
          <ExportButton project={project} />
        </div>
      </header>

      <div className="studio__stage">
        <div className="studio__viewport">
          <EnginePreview project={project} positionUs={positionUs} />
          <PlaybackTransport project={project} positionUs={positionUs} onPositionChange={setPositionUs} />
          <div className="studio__toolbar-section">
            <span className="studio__toolbar-label">Import media</span>
            <div className="studio__import-row">
              <ImageImport project={project} onChange={setProject} />
              <VideoImport project={project} onChange={setProject} />
              <AudioImport project={project} onChange={setProject} />
            </div>
          </div>
        </div>

        <aside className="studio__sidebar">
          {!sidebarHasContent && (
            <p className="studio__sidebar-empty">
              Pilih clip di timeline untuk mengatur transisi, efek, dan properti lainnya.
            </p>
          )}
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
        </aside>
      </div>

      <div className="studio__timeline-dock">
        <div className="studio__timeline-toolbar">
          <div className="split-controls">
            <button type="button" onClick={handleSplit} disabled={!canSplit || splitStatus === 'splitting'} title="Potong clip di posisi playhead">
              ✂ {splitStatus === 'splitting' ? 'Memotong...' : 'Split Clip'}
            </button>
            <button
              type="button"
              onClick={handleDelete}
              disabled={!selectedClipForSplit}
              title="Hapus clip, sisakan gap (tidak menggeser clip lain)"
            >
              🗑 Delete
            </button>
            <button
              type="button"
              onClick={handleRippleDelete}
              disabled={!selectedClipForSplit}
              title="Hapus clip & tutup gap (geser clip sesudahnya di track yang sama)"
            >
              🗑↤ Ripple Delete
            </button>
            {splitStatus === 'error' && <p className="split-controls__error">{splitErrorMessage}</p>}
          </div>
          <div className="group-controls">
            <button type="button" onClick={handleGroup} disabled={groupSelectionList.length < 2} title="Gabungkan clip yang dipilih (Ctrl/Cmd+klik) jadi satu grup">
              🔗 Group ({groupSelectionList.length})
            </button>
            <button type="button" onClick={handleUngroup} disabled={!selectedClipGroupId} title="Lepas clip yang dipilih dari grupnya">
              ✂🔗 Ungroup
            </button>
            {groupError && <p className="group-controls__error">{groupError}</p>}
          </div>
          <div className="bulk-controls">
            <button
              type="button"
              className={bulkSelectionMode ? 'bulk-controls__toggle bulk-controls__toggle--active' : 'bulk-controls__toggle'}
              onClick={handleToggleBulkSelectionMode}
              title="Aktifkan mode pilih banyak clip sekaligus (tap/klik tiap clip untuk toggle, tanpa perlu Ctrl/Shift -- jalan juga di layar sentuh)"
            >
              ☑ {bulkSelectionMode ? 'Selesai Pilih' : 'Pilih Banyak'}
            </button>
            {bulkSelectionMode && (
              <>
                <span className="bulk-controls__count">{bulkSelectionList.length} terpilih</span>
                <button
                  type="button"
                  onClick={handleBulkDelete}
                  disabled={bulkSelectionList.length === 0}
                  title="Hapus semua clip terpilih, sisakan gap (tidak menggeser clip lain)"
                >
                  🗑 Hapus Terpilih
                </button>
                <button
                  type="button"
                  onClick={handleBulkRippleDelete}
                  disabled={bulkSelectionList.length === 0}
                  title="Hapus semua clip terpilih & tutup gap (ripple, per track yang sama)"
                >
                  🗑↤ Ripple Delete Terpilih
                </button>
              </>
            )}
          </div>
        </div>
        <div className="studio__timeline-scroll">
          <Timeline
            project={project}
            onChange={setProject}
            positionUs={positionUs}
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
            groupSelection={groupSelectionClipIds}
            onToggleGroupSelection={handleToggleGroupSelection}
            bulkSelectionMode={bulkSelectionMode}
            bulkSelection={bulkSelectionClipIds}
            onToggleBulkSelection={handleToggleBulkSelection}
          />
        </div>
      </div>
    </main>
  )
}

export default Dashboard
