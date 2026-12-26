package my.id.montela.app

import android.content.Context
import android.content.SharedPreferences

/** Pengaturan aplikasi (sidebar beranda). */
val Context.settings: SharedPreferences
    get() = getSharedPreferences("montela", Context.MODE_PRIVATE)

const val KEY_LIGHT_PREVIEW = "lightPreview"
const val KEY_IMAGE_SECONDS = "imageSeconds"
const val KEY_TEXT_SECONDS = "textSeconds"

val Context.lightPreview: Boolean get() = settings.getBoolean(KEY_LIGHT_PREVIEW, false)
val Context.imageDurationUs: Long get() = settings.getInt(KEY_IMAGE_SECONDS, 5) * 1_000_000L
/** Juga dipakai klip bentuk. */
val Context.textDurationUs: Long get() = settings.getInt(KEY_TEXT_SECONDS, 3) * 1_000_000L
