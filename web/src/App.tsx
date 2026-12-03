import { BrowserRouter, Routes, Route } from 'react-router-dom'
import Landing from './Landing'
import Dashboard from './Dashboard'

/**
 * Root routing: landing SEO-friendly di '/' (lihat Landing.tsx), app editor
 * di '/dashboard' (lihat Dashboard.tsx) -- satu domain, beda path, sesuai
 * keputusan arsitektur (lihat docs/architecture.md). Dideploy sebagai SPA
 * ke Cloudflare Pages dengan fallback _redirects supaya /dashboard (dan
 * path lain) tetap serve index.html, bukan 404, saat diakses langsung
 * (reload / direct link) -- lihat public/_redirects.
 */
function App() {
  return (
    <BrowserRouter>
      <Routes>
        <Route path="/" element={<Landing />} />
        <Route path="/dashboard" element={<Dashboard />} />
      </Routes>
    </BrowserRouter>
  )
}

export default App
