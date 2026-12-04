import { useState } from 'react'
import type { ClipData, ProjectData, TextAlign, TextLayerData } from './timelineTypes'

/**
 * Panel untuk tambah clip teks baru DAN edit clip teks yang sudah ada di
 * timeline (dua mode yang sama form-nya, dibedakan oleh `selectedClip`).
 *
 * Mode edit aktif ketika `selectedClip` diisi (user mengklik sebuah clip
 * teks di `Timeline.tsx` -- lihat `onSelectClip`). Form di-pre-fill dari
 * `selectedClip.text`, dan submit menimpa field `text` clip itu di tempat
 * (bukan membuat clip baru). Mode tambah aktif saat `selectedClip` kosong:
 * submit membuat clip baru di track Text PERTAMA yang ada (sama pola seperti
 * `AudioImport.tsx` untuk track Audio), ditaruh setelah clip terakhir di
 * track itu supaya tidak overlap otomatis.
 *
 * `Dashboard.tsx` me-remount komponen ini lewat `key={selectedClip?.clipId
 * ?? 'new'}` setiap kali selection berubah -- itu cara idiomatic React untuk
 * mereset state form saat identity "subjek yang sedang diedit" berubah,
 * dibanding `useEffect` yang memicu render tambahan untuk hal yang
 * sebenarnya bisa diturunkan langsung dari props (lihat `useState(...)` di
 * bawah: nilai AWAL `draft` sudah benar untuk clip manapun yang sedang
 * dipilih saat komponen (ter-)mount, karena key berbeda = instance baru).
 */
interface TextEditorProps {
  project: ProjectData
  selectedClip: { trackId: string; clipId: string } | null
  onChange: (project: ProjectData) => void
  onDoneEditing: () => void
}

let nextTextClipSeq = 1

const DEFAULT_TEXT: TextLayerData = {
  content: 'Teks baru',
  font_size: 32,
  color: [255, 255, 255, 255],
  align: 'Center',
  bold: false,
  italic: false,
}

function rgbaToHex([r, g, b]: [number, number, number, number]): string {
  return `#${[r, g, b].map((c) => c.toString(16).padStart(2, '0')).join('')}`
}

function hexToRgba(hex: string, alpha: number): [number, number, number, number] {
  const r = parseInt(hex.slice(1, 3), 16)
  const g = parseInt(hex.slice(3, 5), 16)
  const b = parseInt(hex.slice(5, 7), 16)
  return [r, g, b, alpha]
}

function TextEditor({ project, selectedClip, onChange, onDoneEditing }: TextEditorProps) {
  const textTrack = project.tracks.find((t) => t.kind === 'Text')

  const editingClip: ClipData | null = selectedClip
    ? project.tracks.find((t) => t.id === selectedClip.trackId)?.clips.find((c) => c.id === selectedClip.clipId) ?? null
    : null

  const [draft, setDraft] = useState<TextLayerData>(editingClip?.text ?? DEFAULT_TEXT)

  function handleSubmit(event: React.FormEvent) {
    event.preventDefault()

    if (editingClip && selectedClip) {
      const nextProject: ProjectData = {
        ...project,
        tracks: project.tracks.map((t) =>
          t.id !== selectedClip.trackId
            ? t
            : { ...t, clips: t.clips.map((c) => (c.id === editingClip.id ? { ...c, text: draft } : c)) },
        ),
      }
      onChange(nextProject)
      onDoneEditing()
      return
    }

    if (!textTrack) return

    const lastClipEnd = textTrack.clips.reduce((max, clip) => Math.max(max, clip.start_at + clip.duration), 0)
    const id = `text-${nextTextClipSeq++}`

    const nextProject: ProjectData = {
      ...project,
      tracks: project.tracks.map((t) =>
        t.id !== textTrack.id
          ? t
          : {
              ...t,
              clips: [
                ...t.clips,
                {
                  id,
                  source_id: `text:${id}`,
                  start_at: lastClipEnd,
                  duration: 2_000_000, // default 2 detik, bisa digeser/diresize lewat timeline nanti
                  source_in: 0,
                  text: draft,
                },
              ],
            },
      ),
    }
    onChange(nextProject)
    setDraft(DEFAULT_TEXT)
  }

  if (!textTrack) {
    return <p className="text-editor__hint">Tambah track Teks dulu (tombol "+ Teks" di timeline) untuk menambah teks.</p>
  }

  return (
    <form className="text-editor" onSubmit={handleSubmit}>
      <p className="text-editor__title">{editingClip ? 'Edit Teks' : 'Tambah Teks'}</p>

      <label className="text-editor__field">
        <span>Konten</span>
        <textarea
          value={draft.content}
          onChange={(e) => setDraft({ ...draft, content: e.target.value })}
          rows={2}
        />
      </label>

      <div className="text-editor__row">
        <label className="text-editor__field">
          <span>Ukuran font</span>
          <input
            type="number"
            min={1}
            value={draft.font_size}
            onChange={(e) => setDraft({ ...draft, font_size: Number(e.target.value) || 1 })}
          />
        </label>

        <label className="text-editor__field">
          <span>Warna</span>
          <input
            type="color"
            value={rgbaToHex(draft.color)}
            onChange={(e) => setDraft({ ...draft, color: hexToRgba(e.target.value, draft.color[3]) })}
          />
        </label>

        <label className="text-editor__field">
          <span>Rata</span>
          <select value={draft.align} onChange={(e) => setDraft({ ...draft, align: e.target.value as TextAlign })}>
            <option value="Left">Kiri</option>
            <option value="Center">Tengah</option>
            <option value="Right">Kanan</option>
          </select>
        </label>
      </div>

      <div className="text-editor__row">
        <label className="text-editor__checkbox">
          <input
            type="checkbox"
            checked={draft.bold}
            onChange={(e) => setDraft({ ...draft, bold: e.target.checked })}
          />
          <span>Bold</span>
        </label>
        <label className="text-editor__checkbox">
          <input
            type="checkbox"
            checked={draft.italic}
            onChange={(e) => setDraft({ ...draft, italic: e.target.checked })}
          />
          <span>Italic</span>
        </label>
      </div>

      <div className="text-editor__actions">
        <button type="submit">{editingClip ? 'Simpan Perubahan' : 'Tambah Teks'}</button>
        {editingClip && (
          <button type="button" onClick={onDoneEditing}>
            Batal
          </button>
        )}
      </div>
    </form>
  )
}

export default TextEditor
