// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

package io.github.admnwk.rustnf

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * A senha do certificado, cifrada com uma chave AES que mora no Android Keystore (nunca sai do
 * aparelho nem do hardware seguro, quando ele existe). So' o texto cifrado fica nas preferencias
 * do app.
 */
class Senhas(context: Context) {
    private val prefs = context.getSharedPreferences("senhas", Context.MODE_PRIVATE)

    private fun chave(): SecretKey {
        val ks = KeyStore.getInstance(PROVEDOR).apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gerador = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVEDOR)
        gerador.init(
            KeyGenParameterSpec.Builder(
                ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gerador.generateKey()
    }

    fun guardar(senha: String) {
        val cifra = Cipher.getInstance(TRANSFORMACAO)
        cifra.init(Cipher.ENCRYPT_MODE, chave())
        val cifrado = cifra.doFinal(senha.toByteArray(Charsets.UTF_8))
        prefs.edit()
            .putString(CAMPO_IV, Base64.encodeToString(cifra.iv, Base64.NO_WRAP))
            .putString(CAMPO_SENHA, Base64.encodeToString(cifrado, Base64.NO_WRAP))
            .apply()
    }

    /** A senha guardada; `null` se nao ha ou se a chave do Keystore se perdeu. */
    fun ler(): String? {
        val iv = prefs.getString(CAMPO_IV, null) ?: return null
        val cifrado = prefs.getString(CAMPO_SENHA, null) ?: return null
        return try {
            val cifra = Cipher.getInstance(TRANSFORMACAO)
            cifra.init(
                Cipher.DECRYPT_MODE,
                chave(),
                GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)),
            )
            String(cifra.doFinal(Base64.decode(cifrado, Base64.NO_WRAP)), Charsets.UTF_8)
        } catch (_: Exception) {
            null
        }
    }

    fun apagar() {
        prefs.edit().remove(CAMPO_IV).remove(CAMPO_SENHA).apply()
    }

    private companion object {
        const val PROVEDOR = "AndroidKeyStore"
        const val ALIAS = "rustnf_senha_certificado"
        const val TRANSFORMACAO = "AES/GCM/NoPadding"
        const val CAMPO_IV = "iv"
        const val CAMPO_SENHA = "senha"
    }
}
