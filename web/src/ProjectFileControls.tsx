import { useRef, useState } from 'react'
import { exportProjectFile, importProjectFile } from './projectFile'
import type { ProjectData } from './timelineTypes'

/**
 * Tombol "Save As" (unduh file .montela) dan "Open" (buka file .montela)
 * untuk project -- pelengkap autosave localStorage di `useProjectHistory.ts`
 * (yang otomatis & tidak butuh aksi user, tapi tidak portable ke komputer
 * lain). Lihat `projectFile.ts` untuk format file-nya (ZIP via fflate).
 */
interface ProjectFileControlsProps {
  project: ProjectData
  onOpenProject: (project: ProjectData) => void
}

function sanitizeFileName(name: string): string {
  return name.trim().replace(/[^a-zA-Z0-9-_ ]/g, '').replace(/\s+/g, '-') || 'project'
}

function ProjectFileControls({ project, onOpenProject }: ProjectFileControlsProps) {
  const inputRef = useRef<HTMLInputElement>(null)
  const [status, setStatus] = useState<'idle' | 'saving' | 'opening' | 'error'>('idle')
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  function handleSaveAs() {
    setStatus('saving')
    setErrorMessage(null)
    try {
      const blob = exportProjectFile(project)
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `${sanitizeFileName(project.name)}.montela`
      a.click()
      URL.revokeObjectURL(url)
      setStatus('idle')
    } catch (err) {
      console.error(err)
      setErrorMessage(err instanceof Error ? err.message : String(err))
      setStatus('error')
    }
  }

  async function handleFileChange(event: React.ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0]
    event.target.value = '' // supaya bisa pilih file yang sama lagi nanti
    if (!file) return

    setStatus('opening')
    setErrorMessage(null)
    try {
      const openedProject = await importProjectFile(file)
      onOpenProject(openedProject)
      setStatus('idle')
    } catch (err) {
      console.error(err)
      setErrorMessage(err instanceof Error ? err.message : String(err))
      setStatus('error')
    }
  }

  return (
    <div className="project-file-controls">
      <button type="button" onClick={handleSaveAs} disabled={status === 'saving' || status === 'opening'}>
        {status === 'saving' ? 'Menyimpan...' : 'Save As (.montela)'}
      </button>
      <button type="button" onClick={() => inputRef.current?.click()} disabled={status === 'saving' || status === 'opening'}>
        {status === 'opening' ? 'Membuka...' : 'Open (.montela)'}
      </button>
      <input ref={inputRef} type="file" accept=".montela" onChange={handleFileChange} hidden />
      {status === 'error' && <p className="project-file-controls__error">Gagal: {errorMessage}</p>}
    </div>
  )
}

export default ProjectFileControls
