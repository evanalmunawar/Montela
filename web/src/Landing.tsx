import { Link } from 'react-router-dom'
import './Landing.css'

/**
 * Landing page di path root ('/') -- halaman publik, statis, fokus SEO
 * (judul jelas, konten teks sebagai H1/paragraf biasa, bukan canvas/app
 * shell). App editor sungguhan ada di /dashboard (lihat Dashboard.tsx),
 * sengaja dipisah path (bukan domain terpisah) sesuai keputusan arsitektur
 * -- lihat docs/architecture.md & docs/roadmap.md Fase 1.
 */
function Landing() {
  return (
    <main className="landing">
      <section className="landing__hero">
        <h1>Montela</h1>
        <p className="landing__tagline">Video editor profesional, gratis, dibangun dari nol.</p>
        <p className="landing__description">
          Montela adalah aplikasi edit video yang berjalan langsung di browser kamu -- tanpa instalasi, tanpa biaya
          berlangganan, tanpa watermark. Dibangun dengan engine render custom supaya cepat dan ringan.
        </p>
        <Link to="/dashboard" className="landing__cta">
          Mulai Edit
        </Link>
      </section>

      <section className="landing__features">
        <h2>Kenapa Montela</h2>
        <ul>
          <li>100% gratis, tanpa watermark</li>
          <li>Langsung jalan di browser, tanpa instalasi</li>
          <li>Engine render cepat (dibangun dengan Rust &amp; WebAssembly)</li>
        </ul>
      </section>
    </main>
  )
}

export default Landing
