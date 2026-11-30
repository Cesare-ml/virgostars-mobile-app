package it.virgostars.mobile

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.system.Os
import android.widget.Toast
import java.io.File
import java.io.FileOutputStream
import java.util.UUID
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.nio.ByteBuffer
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.spec.GCMParameterSpec

/** Captures the launch time only. The app asks for a place before saving. */
class MomentShortcutActivity : Activity() {
    companion object {
        private const val ALIAS = "it.virgostars.mobile.moment.v1"
        private val MAGIC = byteArrayOf(0x56, 0x53, 0x4d, 0x31)
        private fun keyStore(): KeyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        private fun keyForCapture(folder: File): java.security.Key {
            val store = keyStore()
            val existing = store.getKey(ALIAS, null)
            if (existing != null) return existing
            if ((folder.listFiles() ?: throw IllegalStateException()).isNotEmpty()) throw IllegalStateException()
            val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            generator.init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256).build())
            return generator.generateKey()
        }
        @JvmStatic
        @androidx.annotation.Keep
        fun decryptMoment(id: String, sealed: ByteArray): Long {
            require(sealed.size == 40 && sealed.copyOfRange(0, 4).contentEquals(MAGIC))
            val key = keyStore().getKey(ALIAS, null) ?: throw IllegalStateException()
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, sealed.copyOfRange(4, 16)))
            cipher.updateAAD(id.toByteArray(Charsets.US_ASCII))
            val plain = cipher.doFinal(sealed.copyOfRange(16, sealed.size))
            try { require(plain.size == 8); return ByteBuffer.wrap(plain).long }
            finally { plain.fill(0) }
        }
    }
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Configuration recreation must not create a second event.
        if (savedInstanceState != null) { finish(); return }
        if (intent?.action != "it.virgostars.mobile.MOMENT_CHART") { finish(); return }
        val instant = System.currentTimeMillis()
        try {
            val folder = File(noBackupFilesDir, "virgostars-archive-v1/moment-shortcuts-v1")
            if (!folder.isDirectory && !folder.mkdirs()) throw IllegalStateException()
            val files = folder.listFiles() ?: throw IllegalStateException()
            if (files.size >= 32) throw IllegalStateException()
            val key = keyForCapture(folder)
            val id = UUID.randomUUID().toString()
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key)
            cipher.updateAAD(id.toByteArray(Charsets.US_ASCII))
            val plain = ByteBuffer.allocate(8).putLong(instant).array()
            val encrypted = try { cipher.doFinal(plain) } finally { plain.fill(0) }
            val sealed = MAGIC + cipher.iv + encrypted
            require(sealed.size == 40)
            val file = File(folder, "moment-$id.event")
            val staging = File(folder, "pending-$id.tmp")
            if (!staging.createNewFile()) throw IllegalStateException()
            try {
                FileOutputStream(staging).use { output ->
                    output.write(sealed)
                    output.fd.sync()
                }
                if (file.exists()) throw IllegalStateException()
                Os.rename(staging.absolutePath, file.absolutePath)
            } catch (error: Exception) {
                staging.delete()
                throw error
            }
            startActivity(Intent(this, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            })
        } catch (_: Exception) {
            Toast.makeText(this, R.string.moment_shortcut_error, Toast.LENGTH_LONG).show()
        }
        finish()
    }
}
