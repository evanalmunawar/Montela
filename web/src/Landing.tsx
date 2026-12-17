import { Link } from 'react-router-dom'
import './Landing.css'

/**
 * Beranda aplikasi di path root ('/') -- bukan landing marketing generik,
 * tapi "home screen" software editing: dibuka dengan mockup timeline
 * sungguhan (dibangun CSS murni, bukan screenshot/gambar), supaya halaman
 * ini sendiri terasa seperti cuplikan dari dalam aplikasi, bukan penjelasan
 * dari luar tentangnya. App editor sungguhan ada di /dashboard (lihat
 * Dashboard.tsx) -- sengaja dipisah path (bukan domain terpisah) sesuai
 * keputusan arsitektur, lihat docs/architecture.md & docs/roadmap.md Fase 1.
 */
function Landing() {
  return (
    <main className="home">
      <header className="home__nav">
        <div className="home__brand">
          <LogoMark />
          <span>Montela</span>
        </div>
        <Link to="/dashboard" className="home__nav-cta">
          Buka editor
        </Link>
      </header>

      <section className="home__hero">
        <div className="home__hero-copy">
          <h1>Edit video selevel studio, di mana pun kamu kerja.</h1>
          <p>
            Montela adalah editor video gratis dengan engine render sendiri, dibangun dari nol dengan
            Rust. Tersedia di browser, desktop, dan Android -- tanpa watermark, tanpa langganan.
          </p>
          <div className="home__hero-actions">
            <Link to="/dashboard" className="home__cta-primary">
              Mulai di browser
            </Link>
            <span className="home__hero-note">Tidak perlu akun. Proyek tersimpan di perangkatmu.</span>
          </div>
        </div>

        <TimelineMockup />
      </section>

      <section className="home__panels">
        <article className="home__panel">
          <PanelIconLayers />
          <h2>Compositing bertingkat</h2>
          <p>Mask bentuk dan track, keyframe pada posisi, skala, opacity, dan speed ramping per klip.</p>
        </article>
        <article className="home__panel">
          <PanelIconEngine />
          <h2>Engine render sendiri</h2>
          <p>Dekoder video, gambar, dan vektor ditulis langsung di atas FFmpeg dan Rust -- bukan susunan library siap pakai.</p>
        </article>
        <article className="home__panel">
          <PanelIconExport />
          <h2>Export ke mana saja</h2>
          <p>Preset rasio untuk TikTok, Reels, dan YouTube. Versi desktop dan Android tersedia untuk render native.</p>
        </article>
      </section>

      <footer className="home__footer">
        <span>Montela — proyek pribadi, dikembangkan di depan umum.</span>
        <a href="https://github.com/evanalmunawar/montela" target="_blank" rel="noreferrer">
          Lihat kode sumber
        </a>
      </footer>
    </main>
  )
}

/** Mark logo kecil di nav -- tombol play terbelah (splice), sama dengan docs/assets/logo/. */
function LogoMark() {
  return (
    <svg width="28" height="28" viewBox="0 0 512 512" aria-hidden="true">
      <defs>
        <linearGradient id="montelaGrad" gradientUnits="userSpaceOnUse" x1="140" y1="0" x2="422" y2="0">
          <stop offset="0" stopColor="#3b82f6" />
          <stop offset="1" stopColor="#81d4fa" />
        </linearGradient>
      </defs>
      <rect width="512" height="512" rx="112" fill="#0b0e16" />
      <path transform="translate(-22 0)" fill="url(#montelaGrad)" d="M140 112Q140 82 168 97L308 177 222 415 168 415Q140 415 140 388zM340 143l66 38q34 25 0 50L260 392z" />
    </svg>
  )
}

/**
 * Mockup timeline -- elemen paling berani di halaman ini, dibangun murni
 * dari CSS/markup (bukan screenshot), representasi literal dari apa yang
 * sebenarnya dikerjakan di dalam editor: track, klip berwarna sesuai jenis
 * (video/audio/teks), waveform sederhana, dan playhead. Tidak interaktif,
 * murni dekoratif untuk beranda.
 */
function TimelineMockup() {
  return (
    <div className="timeline-mock" aria-hidden="true">
      <div className="timeline-mock__preview">
        <div className="timeline-mock__preview-frame">
          <div className="timeline-mock__preview-overlay" />
        </div>
      </div>
      <div className="timeline-mock__tracks">
        <div className="timeline-mock__track">
          <span className="timeline-mock__label">Teks</span>
          <div className="timeline-mock__track-lane">
            <div className="timeline-mock__clip timeline-mock__clip--text" style={{ left: '8%', width: '22%' }} />
          </div>
        </div>
        <div className="timeline-mock__track">
          <span className="timeline-mock__label">Video 1</span>
          <div className="timeline-mock__track-lane">
            <div className="timeline-mock__clip timeline-mock__clip--video" style={{ left: '2%', width: '38%' }} />
            <div className="timeline-mock__clip timeline-mock__clip--video" style={{ left: '42%', width: '50%' }} />
          </div>
        </div>
        <div className="timeline-mock__track">
          <span className="timeline-mock__label">Audio</span>
          <div className="timeline-mock__track-lane">
            <div className="timeline-mock__clip timeline-mock__clip--audio" style={{ left: '2%', width: '90%' }}>
              <Waveform />
            </div>
          </div>
        </div>
        <div className="timeline-mock__playhead" />
      </div>
    </div>
  )
}

function Waveform() {
  const bars = [3, 7, 4, 9, 6, 10, 5, 8, 3, 6, 9, 4, 7, 5, 10, 6, 3, 8, 5, 7, 4, 9, 6, 3]
  return (
    <svg viewBox="0 0 120 20" preserveAspectRatio="none" className="timeline-mock__waveform">
      {bars.map((h, i) => (
        <rect key={i} x={i * 5} y={10 - h / 2} width="3" height={h} rx="1" />
      ))}
    </svg>
  )
}

function PanelIconLayers() {
  return (
    <svg width="32" height="32" viewBox="0 0 32 32" aria-hidden="true">
      <path d="M16 4 L28 10 L16 16 L4 10 Z" fill="none" stroke="#3b82f6" strokeWidth="2" strokeLinejoin="round" />
      <path d="M4 16 L16 22 L28 16" fill="none" stroke="#3b82f6" strokeWidth="2" strokeLinejoin="round" opacity="0.6" />
      <path d="M4 22 L16 28 L28 22" fill="none" stroke="#3b82f6" strokeWidth="2" strokeLinejoin="round" opacity="0.35" />
    </svg>
  )
}

function PanelIconEngine() {
  return (
    <svg width="32" height="32" viewBox="0 0 32 32" aria-hidden="true">
      <rect x="12" y="12" width="8" height="8" rx="1.5" fill="none" stroke="#81d4fa" strokeWidth="2" />
      <path
        d="M16 4 V9 M16 23 V28 M4 16 H9 M23 16 H28 M8 8 L11 11 M21 21 L24 24 M24 8 L21 11 M11 21 L8 24"
        stroke="#81d4fa"
        strokeWidth="2"
        strokeLinecap="round"
      />
    </svg>
  )
}

function PanelIconExport() {
  return (
    <svg width="32" height="32" viewBox="0 0 32 32" aria-hidden="true">
      <path d="M16 4 V20" stroke="#3b82f6" strokeWidth="2" strokeLinecap="round" />
      <path d="M9 13 L16 20 L23 13" fill="none" stroke="#3b82f6" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
      <path d="M5 24 H27 V28 H5 Z" fill="#3b82f6" opacity="0.25" />
    </svg>
  )
}

export default Landing
